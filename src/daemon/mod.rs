use std::sync::Arc;

use crate::api::socket::SandboxdSocketServer;
use crate::util::result::PalinodeResult;

pub mod config;
pub mod exec;
pub mod runtime;
pub mod supervisor;

pub use supervisor::{SandboxSupervisor, SupervisorError, SupervisorEvent, SupervisorHandle};

pub async fn run_daemon() -> PalinodeResult<()> {
    let config = config::DaemonConfig::default();
    config.prepare().await?;

    let supervisor = Arc::new(SandboxSupervisor::new(config.clone()));
    let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor);
    server.run().await
}
