use crate::api::SandboxId;
use crate::util::result::PalinodeResult;

pub struct TeardownPlan;

impl TeardownPlan {
    pub fn new() -> Self {
        TeardownPlan
    }

    pub async fn execute(&self, sandbox_id: SandboxId) -> PalinodeResult<()> {
        let _ = sandbox_id;
        // TODO(S8): implement teardown sequencing and audits.
        Ok(())
    }
}
