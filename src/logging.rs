use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tracing_subscriber::{fmt, EnvFilter};

use crate::api::{ReasonCode, RunOutcome, SandboxId, SandboxPhase};
use crate::util::result::PalinodeResult;

/// Configures structured logging output with JSON formatting.
pub fn init_logging() {
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    fmt().with_env_filter(env_filter).json().init();
}

#[derive(Clone)]
pub struct SandboxLog {
    sandbox_id: SandboxId,
    path: PathBuf,
    file: Arc<Mutex<std::fs::File>>,
}

impl SandboxLog {
    pub fn new(path: PathBuf, sandbox_id: SandboxId) -> PalinodeResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let file = OpenOptions::new().create(true).append(true).open(&path)?;

        Ok(SandboxLog {
            sandbox_id,
            path,
            file: Arc::new(Mutex::new(file)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn log_phase(&self, phase: SandboxPhase) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "phase",
            "phase": phase,
        }))
    }

    pub fn log_exec_start(
        &self,
        command: &[String],
        timeout_secs: Option<u64>,
        cwd: Option<&str>,
    ) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "exec_start",
            "command": command,
            "timeout_secs": timeout_secs,
            "cwd": cwd,
        }))
    }

    pub fn log_exec_outcome(&self, outcome: &RunOutcome) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "exec_outcome",
            "exit_code": outcome.exit_code,
            "reason": outcome.reason,
            "metrics": outcome.metrics,
        }))
    }

    pub fn log_create(&self) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "create",
        }))
    }

    pub fn log_destroy(&self, reason: Option<&str>) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "destroy",
            "reason": reason,
        }))
    }

    pub fn log_error(&self, reason: ReasonCode, message: &str) -> PalinodeResult<()> {
        self.write(json!({
            "timestamp": current_timestamp(),
            "sandbox_id": self.sandbox_id,
            "event": "error",
            "reason": reason,
            "message": message,
        }))
    }

    fn write(&self, payload: serde_json::Value) -> PalinodeResult<()> {
        let mut guard = self.file.lock().expect("sandbox log poisoned");
        let line = serde_json::to_vec(&payload)?;
        guard.write_all(&line)?;
        guard.write_all(b"\n")?;
        guard.flush()?;
        Ok(())
    }
}

pub fn current_timestamp() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

pub fn log_reason_warning(log: Option<&SandboxLog>, reason: ReasonCode, message: &str) {
    if let Some(logger) = log {
        if let Err(err) = logger.log_error(reason, message) {
            tracing::warn!(error = %err, "failed to log sandbox error");
        }
    }
}
