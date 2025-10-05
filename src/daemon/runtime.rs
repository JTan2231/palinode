use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use thiserror::Error;
use tokio::fs;
use tokio::sync::{Mutex, Notify};
use tokio_util::sync::CancellationToken;

use crate::api::{
    CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ErrorResponse,
    ExecInSandboxRequest, ListSandboxesRequest, PolicyHints, ReasonCode, ResourceLimits,
    RunOutcome, RunRequest, SandboxId, SandboxPhase, SandboxSummary, StatusRequest, StatusResponse,
};
use crate::daemon::config::DaemonConfig;
use crate::daemon::exec::{ExecError, ExecutionResult, Executor};
use crate::logging::SandboxLog;
use crate::metrics::{
    write_persistent_summary, write_run_summary, PrometheusCounters, RunSummary, RuntimeMetrics,
};
use crate::teardown::TeardownPlan;
use crate::util::{fs as fs_util, result::PalinodeError};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

const RECENT_EXECUTION_LIMIT: usize = 5;
const TTL_EXPIRED_REASON: &str = "ttl expired";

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
    #[error("sandbox {0} is not running a command")]
    NotRunning(SandboxId),
}

pub struct SupervisorRuntime {
    config: DaemonConfig,
    executor: Executor,
    state: Mutex<RuntimeState>,
    prometheus: Arc<PrometheusCounters>,
    prometheus_path: PathBuf,
}

struct RuntimeState {
    active: HashMap<SandboxId, PersistentSandbox>,
}

impl SupervisorRuntime {
    pub fn new(config: DaemonConfig) -> Self {
        let prometheus_path = config.prometheus_metrics_path();
        SupervisorRuntime {
            config,
            executor: Executor::new(),
            state: Mutex::new(RuntimeState {
                active: HashMap::new(),
            }),
            prometheus: Arc::new(PrometheusCounters::default()),
            prometheus_path,
        }
    }

    pub async fn execute(&self, request: RunRequest) -> Result<RunOutcome, RuntimeError> {
        if request.command.is_empty() {
            return Err(RuntimeError::InvalidRequest("run_once command is empty"));
        }

        let overall_start = Instant::now();
        let sandbox_id = SandboxId::new();
        let sandbox_root = self.sandbox_root_path(&sandbox_id);
        let logger = SandboxLog::new(self.config.sandbox_log_path(&sandbox_id), sandbox_id).ok();

        self.record_phase(&sandbox_id, SandboxPhase::Preparing, logger.as_ref());
        self.prepare_sandbox_dir(&sandbox_root).await?;

        self.record_phase(&sandbox_id, SandboxPhase::Launching, logger.as_ref());
        self.record_phase(&sandbox_id, SandboxPhase::Running, logger.as_ref());

        if let Some(log) = &logger {
            if let Err(err) = log.log_exec_start(&request.command, request.timeout_secs, None) {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %err,
                    "failed to record exec start in sandbox log"
                );
            }
        }

        let exec_start = Instant::now();
        let timeout = request.timeout_secs.map(Duration::from_secs);
        let execution = self
            .executor
            .run(&request, &sandbox_root, None, timeout, None)
            .await;
        let exec_end = Instant::now();

        self.record_phase(&sandbox_id, SandboxPhase::Teardown, logger.as_ref());
        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        let teardown_start = Instant::now();
        let teardown_result = teardown_plan.execute(sandbox_id).await;
        let teardown_end = Instant::now();
        teardown_result?;
        self.record_phase(&sandbox_id, SandboxPhase::Finished, logger.as_ref());

        let execution_duration_ms = exec_end.duration_since(exec_start).as_millis() as u64;
        let teardown_duration_ms = teardown_end.duration_since(teardown_start).as_millis() as u64;
        let total_duration_ms = teardown_end.duration_since(overall_start).as_millis() as u64;
        let metrics = RuntimeMetrics::with_durations(
            execution_duration_ms,
            teardown_duration_ms,
            total_duration_ms,
        );

        let log_path = logger.as_ref().map(|log| log.path().display().to_string());

        match execution {
            Ok(execution) => {
                let mut outcome = self.build_outcome(sandbox_id, execution, log_path.clone());
                outcome.metrics = metrics.clone();
                if let Some(log) = &logger {
                    if let Err(err) = log.log_exec_outcome(&outcome) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record exec outcome"
                        );
                    }
                }
                self.persist_run_summary(SandboxPhase::Finished, &outcome);
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::TimedOut { stdout, stderr, .. }) => {
                let mut outcome =
                    self.build_timeout_outcome(sandbox_id, stdout, stderr, log_path.clone());
                outcome.metrics = metrics.clone();
                if let Some(log) = &logger {
                    if let Err(err) = log.log_exec_outcome(&outcome) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record timeout outcome"
                        );
                    }
                }
                self.persist_run_summary(SandboxPhase::ExecTimedOut, &outcome);
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::Cancelled { stdout, stderr }) => {
                let mut outcome =
                    self.build_cancelled_outcome(sandbox_id, stdout, stderr, log_path.clone());
                outcome.metrics = metrics.clone();
                if let Some(log) = &logger {
                    if let Err(err) = log.log_exec_outcome(&outcome) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record cancelled outcome"
                        );
                    }
                }
                self.persist_run_summary(SandboxPhase::Finished, &outcome);
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::Spawn { source }) => {
                let mut outcome = self.build_spawn_failure_outcome(
                    sandbox_id,
                    source.to_string(),
                    log_path.clone(),
                );
                outcome.metrics = metrics.clone();
                if let Some(log) = &logger {
                    if let Err(err) = log.log_exec_outcome(&outcome) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record spawn failure outcome"
                        );
                    }
                }
                self.persist_run_summary(SandboxPhase::Finished, &outcome);
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::MissingCommand) => {
                if let Some(log) = &logger {
                    if let Err(err) =
                        log.log_error(ReasonCode::ExecFailed, "run_once command is empty")
                    {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record exec error"
                        );
                    }
                }
                Err(RuntimeError::InvalidRequest("run_once command is empty"))
            }
            Err(err @ ExecError::Wait { .. })
            | Err(err @ ExecError::Capture { .. })
            | Err(err @ ExecError::Join { .. }) => {
                if let Some(log) = &logger {
                    if let Err(log_err) = log.log_error(ReasonCode::Internal, &err.to_string()) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %log_err,
                            "failed to record internal exec error"
                        );
                    }
                }
                Err(RuntimeError::Execution(err))
            }
        }
    }

    pub async fn create(
        &self,
        request: CreateSandboxRequest,
    ) -> Result<StatusResponse, RuntimeError> {
        self.purge_expired_sandboxes().await?;
        let sandbox_id = SandboxId::new();
        let sandbox_root = self.sandbox_root_path(&sandbox_id);
        let logger = SandboxLog::new(self.config.sandbox_log_path(&sandbox_id), sandbox_id).ok();
        let metrics_path = self.config.sandbox_metrics_path(&sandbox_id);

        self.record_phase(&sandbox_id, SandboxPhase::Preparing, logger.as_ref());
        self.prepare_sandbox_dir(&sandbox_root).await?;

        let sandbox = PersistentSandbox::new(
            sandbox_id,
            request.image,
            sandbox_root,
            metrics_path.clone(),
            logger.clone(),
            request.limits,
            request.policy,
            request.ttl_secs,
        );

        if let Some(log) = &logger {
            if let Err(err) = log.log_create() {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %err,
                    "failed to log sandbox create event"
                );
            }
        }

        self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
        let status = sandbox.status_response();

        {
            let mut state = self.state.lock().await;
            state.active.insert(sandbox_id, sandbox);
        }

        if let Err(err) = write_persistent_summary(&metrics_path, &status) {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %err,
                "failed to write initial sandbox metrics summary"
            );
        }

        Ok(status)
    }

    pub async fn exec_in_sandbox(
        &self,
        request: ExecInSandboxRequest,
    ) -> Result<RunOutcome, RuntimeError> {
        let sandbox_id = request.sandbox_id;
        let expired = self.purge_expired_sandboxes().await?;
        if expired.contains(&sandbox_id) {
            return Err(RuntimeError::TtlExpired(sandbox_id));
        }

        let (exec_ctx, logger) = {
            let mut state = self.state.lock().await;
            let sandbox = state
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            let logger = sandbox.log.clone();
            let ctx = sandbox.begin_exec(
                request.command,
                request.environment,
                request.timeout_secs,
                request.cwd,
            )?;
            (ctx, logger)
        };

        self.record_phase(&sandbox_id, SandboxPhase::ExecRunning, logger.as_ref());

        let overall_start = Instant::now();
        let timeout = exec_ctx.run_request.timeout_secs.map(Duration::from_secs);
        let cancel_token = Some(exec_ctx.cancel_token.clone());
        let exec_start = Instant::now();
        let execution = self
            .executor
            .run(
                &exec_ctx.run_request,
                &exec_ctx.sandbox_root,
                exec_ctx.cwd.as_deref(),
                timeout,
                cancel_token,
            )
            .await;
        let exec_end = Instant::now();

        let execution_duration_ms = exec_end.duration_since(exec_start).as_millis() as u64;
        let total_duration_ms = Instant::now().duration_since(overall_start).as_millis() as u64;
        let teardown_duration_ms = total_duration_ms.saturating_sub(execution_duration_ms);
        let metrics = RuntimeMetrics::with_durations(
            execution_duration_ms,
            teardown_duration_ms,
            total_duration_ms,
        );

        let log_path = logger.as_ref().map(|log| log.path().display().to_string());

        match execution {
            Ok(result) => {
                let mut outcome = self.build_outcome(sandbox_id, result, log_path.clone());
                outcome.metrics = metrics.clone();
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::Ready);
                }
                self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::TimedOut { stdout, stderr, .. }) => {
                let mut outcome =
                    self.build_timeout_outcome(sandbox_id, stdout, stderr, log_path.clone());
                outcome.metrics = metrics.clone();
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::ExecTimedOut);
                }
                self.record_phase(&sandbox_id, SandboxPhase::ExecTimedOut, logger.as_ref());
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::Cancelled { stdout, stderr }) => {
                let mut outcome =
                    self.build_cancelled_outcome(sandbox_id, stdout, stderr, log_path.clone());
                outcome.metrics = metrics.clone();
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::Ready);
                }
                self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::Spawn { source }) => {
                let mut outcome = self.build_spawn_failure_outcome(
                    sandbox_id,
                    source.to_string(),
                    log_path.clone(),
                );
                outcome.metrics = metrics.clone();
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.record_execution(outcome.clone(), SandboxPhase::Ready);
                }
                self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
                self.record_prometheus(sandbox_id, &outcome);
                Ok(outcome)
            }
            Err(ExecError::MissingCommand) => {
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.reset_after_error();
                }
                if let Some(log) = &logger {
                    if let Err(err) = log.log_error(ReasonCode::ExecFailed, "exec command is empty")
                    {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %err,
                            "failed to record exec error"
                        );
                    }
                }
                self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
                Err(RuntimeError::InvalidRequest("exec command is empty"))
            }
            Err(err @ ExecError::Wait { .. })
            | Err(err @ ExecError::Capture { .. })
            | Err(err @ ExecError::Join { .. }) => {
                {
                    let mut state = self.state.lock().await;
                    let sandbox = state
                        .active
                        .get_mut(&sandbox_id)
                        .ok_or(RuntimeError::NotFound(sandbox_id))?;
                    sandbox.reset_after_error();
                }
                if let Some(log) = &logger {
                    if let Err(log_err) = log.log_error(ReasonCode::Internal, &err.to_string()) {
                        tracing::warn!(
                            sandbox_id = %sandbox_id,
                            error = %log_err,
                            "failed to record internal exec error"
                        );
                    }
                }
                self.record_phase(&sandbox_id, SandboxPhase::Ready, logger.as_ref());
                Err(RuntimeError::Execution(err))
            }
        }
    }

    pub async fn destroy(&self, request: DestroySandboxRequest) -> Result<(), RuntimeError> {
        let sandbox_id = request.sandbox_id;
        let expired = self.purge_expired_sandboxes().await?;
        if expired.contains(&sandbox_id) {
            return Err(RuntimeError::TtlExpired(sandbox_id));
        }

        let (logger, active_exec) = {
            let mut state = self.state.lock().await;
            let sandbox = state
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            if sandbox.ttl_expired || sandbox.has_ttl_expired() {
                sandbox.ttl_expired = true;
                return Err(RuntimeError::TtlExpired(sandbox_id));
            }
            if sandbox.destroyed {
                return Err(RuntimeError::Destroyed(sandbox_id));
            }
            sandbox.phase = SandboxPhase::Destroying;
            sandbox.is_running = false;
            sandbox.touch();
            let logger = sandbox.log.clone();
            let active = sandbox.cancel_active_execution();
            (logger, active)
        };

        if let Some(active) = active_exec {
            active.wait_for_completion().await;
        }

        self.record_phase(&sandbox_id, SandboxPhase::Destroying, logger.as_ref());

        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        teardown_plan.execute(sandbox_id).await?;

        {
            let mut state = self.state.lock().await;
            if let Some(sandbox) = state.active.get_mut(&sandbox_id) {
                sandbox.mark_destroyed(request.reason.clone());
            }
        }

        self.record_phase(&sandbox_id, SandboxPhase::Destroyed, logger.as_ref());
        Ok(())
    }

    pub async fn status(&self, request: StatusRequest) -> Result<StatusResponse, RuntimeError> {
        let sandbox_id = request.sandbox_id;
        let expired = self.purge_expired_sandboxes().await?;
        if expired.contains(&sandbox_id) {
            return Err(RuntimeError::TtlExpired(sandbox_id));
        }

        let state = self.state.lock().await;
        let sandbox = state
            .active
            .get(&sandbox_id)
            .ok_or(RuntimeError::NotFound(sandbox_id))?;
        if sandbox.ttl_expired || sandbox.has_ttl_expired() {
            return Err(RuntimeError::TtlExpired(sandbox_id));
        }
        Ok(sandbox.status_response())
    }

    pub async fn cancel(&self, request: CancelSandboxRequest) -> Result<RunOutcome, RuntimeError> {
        let sandbox_id = request.sandbox_id;
        let expired = self.purge_expired_sandboxes().await?;
        if expired.contains(&sandbox_id) {
            return Err(RuntimeError::TtlExpired(sandbox_id));
        }

        let (active_exec, logger) = {
            let mut state = self.state.lock().await;
            let sandbox = state
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            if sandbox.ttl_expired || sandbox.has_ttl_expired() {
                sandbox.ttl_expired = true;
                return Err(RuntimeError::TtlExpired(sandbox_id));
            }
            if sandbox.destroyed {
                return Err(RuntimeError::Destroyed(sandbox_id));
            }
            let exec = sandbox
                .active_execution()
                .ok_or(RuntimeError::NotRunning(sandbox_id))?;
            let logger = sandbox.log.clone();
            (exec, logger)
        };

        active_exec.request_cancel();
        if let Some(log) = &logger {
            if let Err(err) = log.log_error(ReasonCode::Cancelled, "cancel requested") {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %err,
                    "failed to record cancel request"
                );
            }
        }
        active_exec.wait_for_completion().await;

        let outcome = {
            let state = self.state.lock().await;
            let sandbox = state
                .active
                .get(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            sandbox
                .recent_executions
                .back()
                .cloned()
                .ok_or(RuntimeError::NotRunning(sandbox_id))?
        };

        Ok(outcome)
    }

    pub async fn list_sandboxes(
        &self,
        request: ListSandboxesRequest,
    ) -> Result<Vec<SandboxSummary>, RuntimeError> {
        self.purge_expired_sandboxes().await?;

        let summaries = {
            let state = self.state.lock().await;
            let mut sandboxes: Vec<&PersistentSandbox> = state
                .active
                .values()
                .filter(|sandbox| request.include_destroyed || !sandbox.destroyed)
                .collect();

            sandboxes.sort_by_key(|sandbox| Reverse(sandbox.created_at_instant));
            sandboxes
                .into_iter()
                .map(PersistentSandbox::summary)
                .collect::<Vec<_>>()
        };

        Ok(summaries)
    }

    async fn purge_expired_sandboxes(&self) -> Result<Vec<SandboxId>, RuntimeError> {
        let expired: Vec<SandboxId> = {
            let state = self.state.lock().await;
            state
                .active
                .iter()
                .filter_map(|(id, sandbox)| {
                    if !sandbox.destroyed && sandbox.has_ttl_expired() {
                        Some(*id)
                    } else {
                        None
                    }
                })
                .collect()
        };

        for sandbox_id in &expired {
            self.expire_sandbox(*sandbox_id).await?;
        }

        Ok(expired)
    }

    async fn expire_sandbox(&self, sandbox_id: SandboxId) -> Result<(), RuntimeError> {
        let (logger, already_destroyed, active_exec) = {
            let mut state = self.state.lock().await;
            let sandbox = state
                .active
                .get_mut(&sandbox_id)
                .ok_or(RuntimeError::NotFound(sandbox_id))?;
            if sandbox.destroyed {
                (sandbox.log.clone(), true, None)
            } else {
                sandbox.phase = SandboxPhase::Destroying;
                sandbox.is_running = false;
                sandbox.touch();
                let logger = sandbox.log.clone();
                let active = sandbox.cancel_active_execution();
                (logger, false, active)
            }
        };

        if already_destroyed {
            return Ok(());
        }

        if let Some(active) = active_exec {
            active.wait_for_completion().await;
        }

        self.record_phase(&sandbox_id, SandboxPhase::Destroying, logger.as_ref());

        let teardown_plan = TeardownPlan::new(self.config.work_dir.clone());
        teardown_plan.execute(sandbox_id).await?;

        {
            let mut state = self.state.lock().await;
            if let Some(sandbox) = state.active.get_mut(&sandbox_id) {
                sandbox.mark_destroyed(Some(TTL_EXPIRED_REASON.to_string()));
                sandbox.ttl_expired = true;
            }
        }

        self.record_phase(&sandbox_id, SandboxPhase::Destroyed, logger.as_ref());
        Ok(())
    }

    fn sandbox_root_path(&self, sandbox_id: &SandboxId) -> PathBuf {
        self.config.work_dir.join(sandbox_id.to_string())
    }

    async fn prepare_sandbox_dir(&self, sandbox_root: &PathBuf) -> Result<(), RuntimeError> {
        fs::create_dir_all(sandbox_root).await?;
        Ok(())
    }

    fn build_outcome(
        &self,
        sandbox_id: SandboxId,
        execution: ExecutionResult,
        log_path: Option<String>,
    ) -> RunOutcome {
        let mut outcome = RunOutcome {
            sandbox_id,
            exit_code: execution.exit_code,
            stdout: execution.stdout,
            stderr: execution.stderr,
            reason: None,
            metrics: RuntimeMetrics::default(),
            log_path,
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
        log_path: Option<String>,
    ) -> RunOutcome {
        RunOutcome {
            sandbox_id,
            exit_code: None,
            stdout,
            stderr,
            reason: Some(ReasonCode::Timeout),
            metrics: RuntimeMetrics::default(),
            log_path,
        }
    }

    fn build_cancelled_outcome(
        &self,
        sandbox_id: SandboxId,
        stdout: String,
        stderr: String,
        log_path: Option<String>,
    ) -> RunOutcome {
        RunOutcome {
            sandbox_id,
            exit_code: None,
            stdout,
            stderr,
            reason: Some(ReasonCode::Cancelled),
            metrics: RuntimeMetrics::default(),
            log_path,
        }
    }

    fn build_spawn_failure_outcome(
        &self,
        sandbox_id: SandboxId,
        stderr: String,
        log_path: Option<String>,
    ) -> RunOutcome {
        RunOutcome {
            sandbox_id,
            exit_code: None,
            stdout: String::new(),
            stderr,
            reason: Some(ReasonCode::ExecFailed),
            metrics: RuntimeMetrics::default(),
            log_path,
        }
    }

    fn log_phase(&self, sandbox_id: &SandboxId, phase: SandboxPhase) {
        tracing::info!(sandbox_id = %sandbox_id, phase = ?phase, "sandbox phase transition");
    }

    fn record_phase(&self, sandbox_id: &SandboxId, phase: SandboxPhase, log: Option<&SandboxLog>) {
        self.log_phase(sandbox_id, phase);
        if let Some(logger) = log {
            if let Err(err) = logger.log_phase(phase) {
                tracing::warn!(
                    sandbox_id = %sandbox_id,
                    error = %err,
                    "failed to write sandbox phase log"
                );
            }
        }
    }

    fn record_prometheus(&self, sandbox_id: SandboxId, outcome: &RunOutcome) {
        self.prometheus.record_outcome(outcome);
        if let Err(err) = self.prometheus.write_to(&self.prometheus_path) {
            tracing::warn!(
                sandbox_id = %sandbox_id,
                error = %err,
                "failed to write prometheus metrics"
            );
        }
    }

    fn persist_run_summary(&self, phase: SandboxPhase, outcome: &RunOutcome) {
        let path = self.config.sandbox_metrics_path(&outcome.sandbox_id);
        let summary = RunSummary {
            sandbox_id: outcome.sandbox_id,
            phase,
            outcome: outcome.clone(),
        };

        if let Err(err) = write_run_summary(&path, &summary) {
            tracing::warn!(
                sandbox_id = %outcome.sandbox_id,
                error = %err,
                "failed to write sandbox metrics summary"
            );
        }
    }
}

impl From<RuntimeError> for ErrorResponse {
    fn from(err: RuntimeError) -> Self {
        match err {
            RuntimeError::InvalidRequest(msg) => ErrorResponse {
                sandbox_id: None,
                reason: ReasonCode::PolicyEnforcementFailed,
                message: msg.to_string(),
            },
            RuntimeError::Execution(exec_err) => ErrorResponse {
                sandbox_id: None,
                reason: ReasonCode::Internal,
                message: exec_err.to_string(),
            },
            RuntimeError::Io(io_err) => ErrorResponse {
                sandbox_id: None,
                reason: ReasonCode::IoError,
                message: io_err.to_string(),
            },
            RuntimeError::Teardown(inner) => match inner {
                PalinodeError::Reasoned {
                    sandbox_id,
                    reason,
                    message,
                } => ErrorResponse {
                    sandbox_id,
                    reason,
                    message,
                },
                other => ErrorResponse {
                    sandbox_id: None,
                    reason: ReasonCode::Internal,
                    message: other.to_string(),
                },
            },
            RuntimeError::NotFound(id) => ErrorResponse {
                sandbox_id: Some(id),
                reason: ReasonCode::NotFound,
                message: format!("sandbox {id} not found"),
            },
            RuntimeError::ConcurrentExec(id) => ErrorResponse {
                sandbox_id: Some(id),
                reason: ReasonCode::ExecFailed,
                message: format!("sandbox {id} already running a command"),
            },
            RuntimeError::Destroyed(id) => ErrorResponse {
                sandbox_id: Some(id),
                reason: ReasonCode::Gone,
                message: format!("sandbox {id} has been destroyed"),
            },
            RuntimeError::TtlExpired(id) => ErrorResponse {
                sandbox_id: Some(id),
                reason: ReasonCode::TtlExpired,
                message: format!("sandbox {id} ttl expired"),
            },
            RuntimeError::NotRunning(id) => ErrorResponse {
                sandbox_id: Some(id),
                reason: ReasonCode::ExecFailed,
                message: format!("sandbox {id} is not running a command"),
            },
        }
    }
}

impl From<RuntimeError> for PalinodeError {
    fn from(err: RuntimeError) -> Self {
        let response: ErrorResponse = err.into();
        response.into()
    }
}

struct PersistentSandbox {
    id: SandboxId,
    image: String,
    limits: ResourceLimits,
    policy: PolicyHints,
    work_dir: PathBuf,
    metrics_path: PathBuf,
    log: Option<SandboxLog>,
    created_at_instant: Instant,
    created_at_wall_time: SystemTime,
    last_updated_wall_time: SystemTime,
    ttl_secs: Option<u64>,
    phase: SandboxPhase,
    is_running: bool,
    destroyed: bool,
    ttl_expired: bool,
    recent_executions: VecDeque<RunOutcome>,
    active_exec: Option<ActiveExecution>,
}

struct ExecContext {
    run_request: RunRequest,
    sandbox_root: PathBuf,
    cwd: Option<PathBuf>,
    cancel_token: CancellationToken,
}

#[derive(Clone)]
struct ActiveExecution {
    token: CancellationToken,
    completion: Arc<Notify>,
}

impl ActiveExecution {
    fn new() -> Self {
        ActiveExecution {
            token: CancellationToken::new(),
            completion: Arc::new(Notify::new()),
        }
    }

    fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    fn request_cancel(&self) {
        self.token.cancel();
    }

    async fn wait_for_completion(&self) {
        self.completion.notified().await;
    }

    fn notify_completion(&self) {
        self.completion.notify_waiters();
    }
}

impl PersistentSandbox {
    fn new(
        id: SandboxId,
        image: String,
        work_dir: PathBuf,
        metrics_path: PathBuf,
        log: Option<SandboxLog>,
        limits: ResourceLimits,
        policy: PolicyHints,
        ttl_secs: Option<u64>,
    ) -> Self {
        let created_at_instant = Instant::now();
        let created_at_wall_time = SystemTime::now();
        PersistentSandbox {
            id,
            image,
            limits,
            policy,
            work_dir,
            metrics_path,
            log,
            created_at_instant,
            created_at_wall_time,
            last_updated_wall_time: created_at_wall_time,
            ttl_secs,
            phase: SandboxPhase::Ready,
            is_running: false,
            destroyed: false,
            ttl_expired: false,
            recent_executions: VecDeque::new(),
            active_exec: None,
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
        if self.ttl_expired {
            return Err(RuntimeError::TtlExpired(self.id));
        }
        if self.is_running {
            return Err(RuntimeError::ConcurrentExec(self.id));
        }
        if self.has_ttl_expired() {
            return Err(RuntimeError::TtlExpired(self.id));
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

        let cwd_display = cwd_path.as_ref().map(|path| path.display().to_string());
        if let Some(log) = &self.log {
            if let Err(err) = log.log_exec_start(
                &run_request.command,
                run_request.timeout_secs,
                cwd_display.as_deref(),
            ) {
                tracing::warn!(
                    sandbox_id = %self.id,
                    error = %err,
                    "failed to log persistent exec start"
                );
            }
        }

        self.is_running = true;
        self.phase = SandboxPhase::ExecRunning;
        let active = ActiveExecution::new();
        let cancel_token = active.token();
        self.active_exec = Some(active);
        self.persist_status();

        Ok(ExecContext {
            run_request,
            sandbox_root: self.work_dir.clone(),
            cwd: cwd_path,
            cancel_token,
        })
    }

    fn record_execution(&mut self, outcome: RunOutcome, phase: SandboxPhase) {
        if self.recent_executions.len() == RECENT_EXECUTION_LIMIT {
            self.recent_executions.pop_front();
        }
        if let Some(log) = &self.log {
            if let Err(err) = log.log_exec_outcome(&outcome) {
                tracing::warn!(
                    sandbox_id = %self.id,
                    error = %err,
                    "failed to log exec outcome"
                );
            }
        }
        self.recent_executions.push_back(outcome);
        self.phase = phase;
        self.is_running = false;
        self.finish_active();
        self.persist_status();
    }

    fn reset_after_error(&mut self) {
        self.is_running = false;
        if !self.destroyed {
            self.phase = SandboxPhase::Ready;
        }
        self.finish_active();
        self.persist_status();
    }

    fn mark_destroyed(&mut self, reason: Option<String>) {
        self.destroyed = true;
        self.is_running = false;
        self.phase = SandboxPhase::Destroyed;
        self.finish_active();
        if let Some(log) = &self.log {
            if let Err(err) = log.log_destroy(reason.as_deref()) {
                tracing::warn!(
                    sandbox_id = %self.id,
                    error = %err,
                    "failed to log sandbox destroy"
                );
            }
        }
        self.persist_status();
    }

    fn finish_active(&mut self) {
        if let Some(active) = self.active_exec.take() {
            active.notify_completion();
        }
    }

    fn cancel_active_execution(&mut self) -> Option<ActiveExecution> {
        if let Some(active) = &self.active_exec {
            active.request_cancel();
            Some(active.clone())
        } else {
            None
        }
    }

    fn active_execution(&self) -> Option<ActiveExecution> {
        self.active_exec.clone()
    }

    fn touch(&mut self) {
        self.last_updated_wall_time = SystemTime::now();
    }

    fn persist_status(&mut self) {
        self.touch();
        let status = self.status_response();
        if let Err(err) = write_persistent_summary(&self.metrics_path, &status) {
            tracing::warn!(
                sandbox_id = %self.id,
                error = %err,
                "failed to write sandbox status summary"
            );
        }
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
            log_path: self
                .log
                .as_ref()
                .map(|log| log.path().display().to_string()),
            created_at: self.created_at_string(),
            last_updated: self.last_updated_string(),
        }
    }

    fn ttl_remaining_secs(&self) -> Option<u64> {
        self.ttl_secs.map(|ttl| {
            let elapsed = self.created_at_instant.elapsed().as_secs();
            ttl.saturating_sub(elapsed)
        })
    }

    fn age_secs(&self) -> Option<u64> {
        Some(self.created_at_instant.elapsed().as_secs())
    }

    fn has_ttl_expired(&self) -> bool {
        match self.ttl_secs {
            Some(ttl) => self.created_at_instant.elapsed() >= Duration::from_secs(ttl),
            None => false,
        }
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

    fn created_at_string(&self) -> Option<String> {
        let datetime: OffsetDateTime = OffsetDateTime::from(self.created_at_wall_time);
        datetime.format(&Rfc3339).ok()
    }

    fn last_updated_string(&self) -> Option<String> {
        let datetime: OffsetDateTime = OffsetDateTime::from(self.last_updated_wall_time);
        datetime.format(&Rfc3339).ok()
    }

    fn summary(&self) -> SandboxSummary {
        SandboxSummary {
            sandbox_id: self.id,
            phase: self.phase,
            created_at: self.created_at_string(),
            last_updated: self.last_updated_string(),
            age_secs: self.age_secs(),
            ttl_remaining_secs: self.ttl_remaining_secs(),
            descriptor: Some(self.image.clone()),
            log_path: self
                .log
                .as_ref()
                .map(|log| log.path().display().to_string()),
            last_exit_reason: self
                .recent_executions
                .back()
                .and_then(|outcome| outcome.reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::config::DaemonConfig;
    use serde_json::Value;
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
    async fn execute_writes_observability_artifacts() {
        let (runtime, config) = setup_runtime().await;
        let request = build_run_request(&["/bin/sh", "-c", "echo observability"], None);

        let outcome = runtime
            .execute(request)
            .await
            .expect("run_once should succeed");

        let sandbox_id = outcome.sandbox_id;
        let log_path = config.sandbox_log_path(&sandbox_id);

        let log_contents = fs::read_to_string(&log_path)
            .await
            .expect("log file should exist");
        assert!(log_contents.contains("\"event\":\"phase\""));
        assert!(log_contents.contains("\"event\":\"exec_outcome\""));

        let metrics_path = config.sandbox_metrics_path(&sandbox_id);
        let metrics_contents = fs::read_to_string(&metrics_path)
            .await
            .expect("metrics summary should exist");
        let summary: Value =
            serde_json::from_str(&metrics_contents).expect("summary should be valid json");
        assert!(
            summary["outcome"]["metrics"]["total_duration_ms"]
                .as_u64()
                .unwrap_or(0)
                > 0,
            "total duration should be populated"
        );

        let prom_path = config.prometheus_metrics_path();
        let prom_contents = fs::read_to_string(&prom_path)
            .await
            .expect("prometheus metrics should exist");
        assert!(prom_contents.contains("palinode_total_runs 1"));

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn create_returns_ready_status() {
        let (runtime, config) = setup_runtime().await;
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
        let (runtime, config) = setup_runtime().await;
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
            .await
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
    async fn destroy_returns_gone_on_repeat() {
        let (runtime, config) = setup_runtime().await;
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

        let err = runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: Some("repeat".into()),
            })
            .await
            .expect_err("second destroy should return an error");

        match err {
            RuntimeError::Destroyed(id) => assert_eq!(id, status.sandbox_id),
            other => panic!("unexpected runtime error: {other:?}"),
        }

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn ttl_expiry_destroys_sandbox_and_blocks_operations() {
        let (runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: Some(1),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        let sandbox_id = status.sandbox_id;
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let err = runtime
            .exec_in_sandbox(ExecInSandboxRequest {
                sandbox_id,
                command: vec!["/bin/sh".into(), "-c".into(), "echo late".into()],
                environment: Vec::new(),
                timeout_secs: Some(1),
                cwd: None,
            })
            .await
            .expect_err("exec after ttl should fail");
        match err {
            RuntimeError::TtlExpired(id) => assert_eq!(id, sandbox_id),
            other => panic!("unexpected runtime error: {other:?}"),
        }

        let status_err = runtime
            .status(StatusRequest { sandbox_id })
            .await
            .expect_err("status after ttl should fail");
        match status_err {
            RuntimeError::TtlExpired(id) => assert_eq!(id, sandbox_id),
            other => panic!("unexpected runtime error: {other:?}"),
        }

        let status_err_repeat = runtime
            .status(StatusRequest { sandbox_id })
            .await
            .expect_err("status after ttl should consistently fail");
        match status_err_repeat {
            RuntimeError::TtlExpired(id) => assert_eq!(id, sandbox_id),
            other => panic!("unexpected runtime error: {other:?}"),
        }

        let destroy_err = runtime
            .destroy(DestroySandboxRequest {
                sandbox_id,
                reason: Some("late".into()),
            })
            .await
            .expect_err("destroy after ttl should fail");
        match destroy_err {
            RuntimeError::TtlExpired(id) => assert_eq!(id, sandbox_id),
            other => panic!("unexpected runtime error: {other:?}"),
        }

        assert_sandbox_removed(&config, sandbox_id).await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn persistent_lifecycle_writes_logs_and_metrics() {
        let (runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        let sandbox_id = status.sandbox_id;
        let log_path = config.sandbox_log_path(&sandbox_id);
        let log_contents = fs::read_to_string(&log_path)
            .await
            .expect("log should exist after create");
        assert!(log_contents.contains("\"event\":\"create\""));

        let exec_outcome = runtime
            .exec_in_sandbox(ExecInSandboxRequest {
                sandbox_id,
                command: vec!["/bin/sh".into(), "-c".into(), "echo persistent".into()],
                environment: Vec::new(),
                timeout_secs: Some(5),
                cwd: None,
            })
            .await
            .expect("exec should succeed");
        assert_eq!(exec_outcome.exit_code, Some(0));

        let updated_log = fs::read_to_string(&log_path)
            .await
            .expect("log should be readable after exec");
        assert!(updated_log.contains("\"event\":\"exec_outcome\""));

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id,
                reason: Some("test".into()),
            })
            .await
            .expect("destroy should succeed");

        let final_log = fs::read_to_string(&log_path)
            .await
            .expect("log should be readable after destroy");
        assert!(final_log.contains("\"event\":\"destroy\""));

        let metrics_path = config.sandbox_metrics_path(&sandbox_id);
        let metrics_contents = fs::read_to_string(&metrics_path)
            .await
            .expect("persistent metrics should exist");
        let summary: Value =
            serde_json::from_str(&metrics_contents).expect("summary should be valid json");
        assert_eq!(
            summary["recent_executions"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0),
            1
        );
        assert_eq!(
            summary["phase"].as_str(),
            Some("destroyed"),
            "sandbox should be marked destroyed"
        );

        let prom_path = config.prometheus_metrics_path();
        let prom_contents = fs::read_to_string(&prom_path)
            .await
            .expect("prometheus metrics should exist");
        assert!(prom_contents.contains("palinode_total_runs 1"));

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn list_sandboxes_returns_active_entries_newest_first() {
        let (runtime, config) = setup_runtime().await;
        let first = runtime
            .create(CreateSandboxRequest {
                image: "image:first".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("first sandbox should be created");
        tokio::time::sleep(Duration::from_millis(10)).await;
        let second = runtime
            .create(CreateSandboxRequest {
                image: "image:second".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("second sandbox should be created");

        let list = runtime
            .list_sandboxes(ListSandboxesRequest::default())
            .await
            .expect("list should succeed");
        assert_eq!(list.len(), 2, "two sandboxes should be listed");
        assert_eq!(list[0].sandbox_id, second.sandbox_id);
        assert_eq!(list[1].sandbox_id, first.sandbox_id);
        assert_eq!(
            list[0].descriptor.as_deref(),
            Some("image:second"),
            "descriptor should default to image"
        );
        assert!(list[0].created_at.is_some(), "created_at should be present");
        assert!(
            list[0].last_updated.is_some(),
            "last_updated should be present"
        );

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn list_sandboxes_can_include_destroyed_entries() {
        let (runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("sandbox should be created");

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: None,
            })
            .await
            .expect("destroy should succeed");

        let list_default = runtime
            .list_sandboxes(ListSandboxesRequest::default())
            .await
            .expect("list default should succeed");
        assert!(
            list_default.is_empty(),
            "destroyed sandbox omitted by default"
        );

        let list_all = runtime
            .list_sandboxes(ListSandboxesRequest {
                include_destroyed: true,
            })
            .await
            .expect("list with destroyed should succeed");
        assert_eq!(
            list_all.len(),
            1,
            "destroyed sandbox included when requested"
        );
        assert_eq!(list_all[0].phase, SandboxPhase::Destroyed);
        assert!(list_all[0].created_at.is_some());
        assert!(list_all[0].last_updated.is_some());

        cleanup(&config).await;
    }

    #[tokio::test]
    async fn cancel_inflight_exec_returns_cancelled_outcome() {
        let (runtime, config) = setup_runtime().await;
        let status = runtime
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: Some(10),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        let sandbox_id = status.sandbox_id;
        let exec_request = ExecInSandboxRequest {
            sandbox_id,
            command: vec!["/bin/sh".into(), "-c".into(), "sleep 5".into()],
            environment: Vec::new(),
            timeout_secs: Some(30),
            cwd: None,
        };

        let (exec_res, cancel_res) = tokio::join!(runtime.exec_in_sandbox(exec_request), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            runtime.cancel(CancelSandboxRequest { sandbox_id }).await
        });

        let exec_outcome = exec_res.expect("exec should resolve");
        let cancel_outcome = cancel_res.expect("cancel should succeed");

        assert_eq!(exec_outcome.reason, Some(ReasonCode::Cancelled));
        assert_eq!(cancel_outcome.reason, Some(ReasonCode::Cancelled));
        assert_eq!(exec_outcome.sandbox_id, sandbox_id);
        assert_eq!(cancel_outcome.sandbox_id, sandbox_id);
        assert!(exec_outcome.exit_code.is_none());

        runtime
            .destroy(DestroySandboxRequest {
                sandbox_id,
                reason: Some("cancellation test".into()),
            })
            .await
            .expect("destroy should succeed");

        cleanup(&config).await;
    }
}
