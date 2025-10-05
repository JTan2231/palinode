use std::path::PathBuf;
use std::sync::Arc;

use crate::daemon::supervisor::SandboxSupervisor;
use crate::util::result::PalinodeResult;

pub struct SandboxdSocketServer {
    socket_path: PathBuf,
    supervisor: Arc<SandboxSupervisor>,
}

impl SandboxdSocketServer {
    pub fn new(socket_path: PathBuf, supervisor: Arc<SandboxSupervisor>) -> Self {
        SandboxdSocketServer {
            socket_path,
            supervisor,
        }
    }

    pub async fn run(&self) -> PalinodeResult<()> {
        tracing::info!(
            path = %self.socket_path.display(),
            "sandboxd socket server stub starting"
        );
        tracing::info!("supervisor configured",);
        Ok(())
    }

    pub fn supervisor(&self) -> &Arc<SandboxSupervisor> {
        &self.supervisor
    }
}
