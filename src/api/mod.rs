use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod client;
pub mod socket;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct SandboxId(Uuid);

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ResourceLimits {
    pub cpu_cores: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub pids_max: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PolicyHints {
    pub allow_network: bool,
    pub privileged: bool,
}

/// Canonical request types understood by both client transports.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "action")]
pub enum SandboxRequest {
    RunOnce(RunRequest),
    Create(CreateSandboxRequest),
    Exec(ExecInSandboxRequest),
    Destroy(DestroySandboxRequest),
    Status(StatusRequest),
    Cancel(CancelSandboxRequest),
    ListSandboxes(ListSandboxesRequest),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub image: String,
    pub command: Vec<String>,
    #[serde(default)]
    pub environment: Vec<(String, String)>,
    #[serde(default)]
    pub limits: ResourceLimits,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub policy: PolicyHints,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSandboxRequest {
    pub image: String,
    #[serde(default)]
    pub limits: ResourceLimits,
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub policy: PolicyHints,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DestroySandboxRequest {
    pub sandbox_id: SandboxId,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancelSandboxRequest {
    pub sandbox_id: SandboxId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecInSandboxRequest {
    pub sandbox_id: SandboxId,
    pub command: Vec<String>,
    #[serde(default)]
    pub environment: Vec<(String, String)>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusRequest {
    pub sandbox_id: SandboxId,
}

/// Parameters controlling the behaviour of [`Client::list_sandboxes`](crate::api::client::Client::list_sandboxes).
///
/// By default only active sandboxes are returned, ordered by their creation
/// time in descending order (newest first). Setting `include_destroyed`
/// retains destroyed entries in the same deterministic order.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ListSandboxesRequest {
    pub include_destroyed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "response")]
pub enum SandboxResponse {
    RunOnce(RunOutcome),
    Exec(RunOutcome),
    Ack(AckResponse),
    Status(StatusResponse),
    ListSandboxes(SandboxListResponse),
    Error(ErrorResponse),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SandboxListResponse {
    pub sandboxes: Vec<SandboxSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AckResponse {
    pub sandbox_id: SandboxId,
}

/// Result returned by a sandbox execution.
///
/// The `log_path` field provides a path to a structured log file when
/// available. On failure the `reason` enumerates a stable [`ReasonCode`], while
/// non-zero exit codes are surfaced via `exit_code` and typically map to
/// `ReasonCode::ExecFailed`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RunOutcome {
    pub sandbox_id: SandboxId,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub reason: Option<ReasonCode>,
    #[serde(default)]
    pub metrics: crate::metrics::RuntimeMetrics,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_path: Option<String>,
}

/// Snapshot-style status information for a persistent sandbox.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StatusResponse {
    pub sandbox_id: SandboxId,
    pub phase: SandboxPhase,
    pub ttl_remaining_secs: Option<u64>,
    pub age_secs: Option<u64>,
    pub last_exit: Option<RunOutcome>,
    #[serde(default)]
    pub recent_executions: Vec<RunOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ErrorResponse {
    pub sandbox_id: Option<SandboxId>,
    pub reason: ReasonCode,
    pub message: String,
}

/// Lightweight representation returned when listing sandboxes.
///
/// The summary exposes stable identifiers alongside lifecycle metadata so
/// operators can build inventory views without issuing per-sandbox status
/// calls.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct SandboxSummary {
    pub sandbox_id: SandboxId,
    pub phase: SandboxPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttl_remaining_secs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub descriptor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_exit_reason: Option<ReasonCode>,
}

/// Stable error taxonomy shared across transports and clients.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReasonCode {
    ImageVerifyFailed,
    RootfsPrepareFailed,
    NamespaceSetupFailed,
    PolicyEnforcementFailed,
    ExecFailed,
    Timeout,
    Cancelled,
    Gone,
    NotFound,
    TtlExpired,
    OomKilled,
    PidsLimitExceeded,
    IoError,
    Internal,
}

impl Default for ReasonCode {
    fn default() -> Self {
        ReasonCode::Internal
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SandboxPhase {
    Preparing,
    Launching,
    Running,
    Teardown,
    Finished,
    Ready,
    ExecRunning,
    ExecTimedOut,
    Destroying,
    Destroyed,
    Unknown,
}

impl Default for SandboxPhase {
    fn default() -> Self {
        SandboxPhase::Unknown
    }
}

impl SandboxId {
    pub fn new() -> Self {
        SandboxId(Uuid::new_v4())
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for SandboxId {
    fn default() -> Self {
        SandboxId::new()
    }
}

impl fmt::Display for SandboxId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for SandboxId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(SandboxId(Uuid::parse_str(s)?))
    }
}
