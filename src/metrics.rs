use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::api::{ReasonCode, RunOutcome, SandboxId, SandboxPhase, StatusResponse};
use crate::util::result::PalinodeResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeMetrics {
    pub cpu_time_ns: u64,
    pub cpu_throttled_ns: u64,
    pub memory_current_bytes: u64,
    pub memory_peak_bytes: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub execution_duration_ms: u64,
    pub teardown_duration_ms: u64,
    pub total_duration_ms: u64,
}

impl Default for RuntimeMetrics {
    fn default() -> Self {
        RuntimeMetrics {
            cpu_time_ns: 0,
            cpu_throttled_ns: 0,
            memory_current_bytes: 0,
            memory_peak_bytes: 0,
            io_read_bytes: 0,
            io_write_bytes: 0,
            execution_duration_ms: 0,
            teardown_duration_ms: 0,
            total_duration_ms: 0,
        }
    }
}

impl RuntimeMetrics {
    pub fn with_durations(
        execution_duration_ms: u64,
        teardown_duration_ms: u64,
        total_duration_ms: u64,
    ) -> Self {
        RuntimeMetrics {
            execution_duration_ms,
            teardown_duration_ms,
            total_duration_ms,
            ..Default::default()
        }
    }
}

#[derive(Default, Debug)]
pub struct PrometheusCounters {
    inner: Mutex<PrometheusSnapshot>,
}

#[derive(Default, Debug, Clone)]
struct PrometheusSnapshot {
    total_runs: u64,
    total_timeouts: u64,
    total_failures: u64,
}

impl PrometheusCounters {
    pub fn record_outcome(&self, outcome: &RunOutcome) {
        let mut snapshot = self.inner.lock().expect("prometheus counters poisoned");
        snapshot.total_runs += 1;
        match outcome.reason {
            Some(ReasonCode::Timeout) => snapshot.total_timeouts += 1,
            Some(_) => snapshot.total_failures += 1,
            None => {}
        }
    }

    pub fn write_to(&self, path: &Path) -> PalinodeResult<()> {
        let snapshot = self
            .inner
            .lock()
            .expect("prometheus counters poisoned")
            .clone();
        let mut file = fs::File::create(path)?;
        writeln!(file, "# TYPE palinode_total_runs counter")?;
        writeln!(file, "palinode_total_runs {}", snapshot.total_runs)?;
        writeln!(file, "# TYPE palinode_total_timeouts counter")?;
        writeln!(file, "palinode_total_timeouts {}", snapshot.total_timeouts)?;
        writeln!(file, "# TYPE palinode_total_failures counter")?;
        writeln!(file, "palinode_total_failures {}", snapshot.total_failures)?;
        Ok(())
    }
}

#[derive(Serialize)]
pub struct RunSummary {
    pub sandbox_id: SandboxId,
    pub phase: SandboxPhase,
    pub outcome: RunOutcome,
}

#[derive(Serialize)]
pub struct PersistentSummary {
    pub sandbox_id: SandboxId,
    pub phase: SandboxPhase,
    pub ttl_remaining_secs: Option<u64>,
    pub age_secs: Option<u64>,
    pub last_exit: Option<RunOutcome>,
    pub recent_executions: Vec<RunOutcome>,
    pub log_path: Option<String>,
}

pub fn write_run_summary(path: &Path, summary: &RunSummary) -> PalinodeResult<()> {
    write_json(path, summary)
}

pub fn write_persistent_summary(path: &Path, status: &StatusResponse) -> PalinodeResult<()> {
    let summary = PersistentSummary {
        sandbox_id: status.sandbox_id,
        phase: status.phase,
        ttl_remaining_secs: status.ttl_remaining_secs,
        age_secs: status.age_secs,
        last_exit: status.last_exit.clone(),
        recent_executions: status.recent_executions.clone(),
        log_path: status.log_path.clone(),
    };

    write_json(path, &summary)
}

fn write_json<T: Serialize>(path: &Path, payload: &T) -> PalinodeResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }

    let json = serde_json::to_vec_pretty(payload)?;
    fs::write(path, json)?;
    Ok(())
}
