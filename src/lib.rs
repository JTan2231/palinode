//! Palinode runtime library exposing clients and shared API types.
//!
//! The bundled examples demonstrate typical usage. Run `cargo run --example run_once`
//! to execute a command via the in-process client without spawning the daemon,
//! or `cargo run --example persistent` for a create/exec/status/destroy flow.

pub mod api;
pub mod cgroups;
pub mod daemon;
pub mod entry;
pub mod logging;
pub mod metrics;
pub mod ns;
pub mod policy;
pub mod rootfs;
pub mod teardown;
pub mod util;

pub use api::client::{Client, InProcessClient, SocketClient};
pub use api::{
    CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest,
    RunRequest, SandboxRequest, SandboxResponse,
};
pub use metrics::RuntimeMetrics;
pub use util::result::{PalinodeError, PalinodeResult};
