use std::path::{Path, PathBuf};

use tokio::fs;

use crate::api::SandboxId;
use crate::util::result::PalinodeResult;

#[derive(Clone, Debug)]
pub struct DaemonConfig {
    pub socket_path: PathBuf,
    pub state_dir: PathBuf,
    pub log_dir: PathBuf,
    pub work_dir: PathBuf,
}

impl DaemonConfig {
    pub fn default_base_dir() -> PathBuf {
        std::env::var("PALINODE_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("palinode"))
    }

    pub fn new(socket_path: PathBuf, state_dir: PathBuf) -> Self {
        let log_dir = state_dir.join("logs");
        let work_dir = state_dir.join("work");
        DaemonConfig {
            socket_path,
            state_dir,
            log_dir,
            work_dir,
        }
    }

    pub fn default() -> Self {
        let base = Self::default_base_dir();
        let socket_path = std::env::var("PALINODE_SOCKET_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|_| base.join("sandboxd.sock"));

        DaemonConfig::new(socket_path, base)
    }

    pub async fn prepare(&self) -> PalinodeResult<()> {
        self.ensure_dir(&self.state_dir).await?;
        self.ensure_dir(&self.log_dir).await?;
        self.ensure_dir(&self.work_dir).await?;
        if let Some(parent) = self.socket_path.parent() {
            self.ensure_dir(parent).await?;
        }
        Ok(())
    }

    async fn ensure_dir(&self, path: &Path) -> PalinodeResult<()> {
        if !path.exists() {
            fs::create_dir_all(path).await?;
        }
        Ok(())
    }

    pub fn sandbox_log_path(&self, sandbox_id: &SandboxId) -> PathBuf {
        self.log_dir.join(format!("{sandbox_id}.log"))
    }

    pub fn sandbox_metrics_path(&self, sandbox_id: &SandboxId) -> PathBuf {
        self.log_dir.join(format!("{sandbox_id}.metrics.json"))
    }

    pub fn prometheus_metrics_path(&self) -> PathBuf {
        self.state_dir.join("metrics.prom")
    }
}
