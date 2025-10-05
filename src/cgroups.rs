use std::path::PathBuf;

use crate::api::SandboxId;
use crate::util::result::PalinodeResult;

pub struct CgroupManager {
    root: PathBuf,
}

impl CgroupManager {
    pub fn new(root: PathBuf) -> Self {
        CgroupManager { root }
    }

    pub fn allocate(&self, sandbox_id: SandboxId) -> PalinodeResult<PathBuf> {
        let path = self.root.join(sandbox_id.to_string());
        // TODO(S5): create cgroup directories and configure controllers.
        Ok(path)
    }

    pub fn teardown(&self, sandbox_id: SandboxId) -> PalinodeResult<()> {
        let _path = self.root.join(sandbox_id.to_string());
        // TODO(S5): remove cgroup subtree and ensure limits are cleared.
        Ok(())
    }
}
