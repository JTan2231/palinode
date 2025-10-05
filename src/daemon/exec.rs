use std::path::Path;

use thiserror::Error;
use tokio::process::Command;

use crate::api::RunRequest;

#[derive(Debug, Error)]
pub enum ExecError {
    #[error("no command provided")]
    MissingCommand,
    #[error("failed to spawn command: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Default, Clone)]
pub struct ExecutionResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Default)]
pub struct Executor;

impl Executor {
    pub fn new() -> Self {
        Executor
    }

    pub async fn run(
        &self,
        request: &RunRequest,
        sandbox_root: &Path,
    ) -> Result<ExecutionResult, ExecError> {
        if request.command.is_empty() {
            return Err(ExecError::MissingCommand);
        }

        let (program, args) = request.command.split_first().unwrap();
        let mut command = Command::new(program);
        command.args(args);
        command.current_dir(sandbox_root);

        for (key, value) in &request.environment {
            command.env(key, value);
        }

        let output = command.output().await?;

        Ok(ExecutionResult {
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}
