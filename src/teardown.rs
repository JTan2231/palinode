use std::path::PathBuf;

use tokio::fs;

use crate::api::SandboxId;
use crate::util::result::PalinodeResult;

pub struct TeardownPlan {
    work_dir: PathBuf,
}

impl TeardownPlan {
    pub fn new(work_dir: PathBuf) -> Self {
        TeardownPlan { work_dir }
    }

    pub async fn execute(&self, sandbox_id: SandboxId) -> PalinodeResult<()> {
        let sandbox_path = self.work_dir.join(sandbox_id.to_string());

        if fs::metadata(&sandbox_path).await.is_ok() {
            fs::remove_dir_all(&sandbox_path).await?;
        }

        Ok(())
    }
}
