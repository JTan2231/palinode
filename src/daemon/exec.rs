use std::path::Path;
use std::time::Duration;

use std::process::Stdio;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::api::RunRequest;

#[derive(Debug, Error)]
pub enum ExecError {
    #[error("no command provided")]
    MissingCommand,
    #[error("failed to spawn command: {source}")]
    Spawn {
        #[source]
        source: std::io::Error,
    },
    #[error("failed while waiting for command: {source}")]
    Wait {
        #[source]
        source: std::io::Error,
    },
    #[error("failed to capture command output: {source}")]
    Capture {
        #[source]
        source: std::io::Error,
    },
    #[error("command timed out after {timeout:?}")]
    TimedOut {
        timeout: Duration,
        stdout: String,
        stderr: String,
    },
    #[error("output task join failed: {source}")]
    Join {
        #[source]
        source: tokio::task::JoinError,
    },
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
        cwd: Option<&Path>,
        timeout: Option<Duration>,
    ) -> Result<ExecutionResult, ExecError> {
        if request.command.is_empty() {
            return Err(ExecError::MissingCommand);
        }

        let (program, args) = request.command.split_first().unwrap();
        let mut command = Command::new(program);
        command.args(args);
        let working_dir = cwd.unwrap_or(sandbox_root);
        command.current_dir(working_dir);
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        command.kill_on_drop(true);

        for (key, value) in &request.environment {
            command.env(key, value);
        }

        let mut child = command
            .spawn()
            .map_err(|source| ExecError::Spawn { source })?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let stdout_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            if let Some(mut reader) = stdout {
                reader.read_to_end(&mut buf).await?;
            }
            Ok::<Vec<u8>, std::io::Error>(buf)
        });

        let stderr_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            if let Some(mut reader) = stderr {
                reader.read_to_end(&mut buf).await?;
            }
            Ok::<Vec<u8>, std::io::Error>(buf)
        });

        let status = if let Some(timeout) = timeout {
            match tokio::time::timeout(timeout, child.wait()).await {
                Ok(status) => status.map_err(|source| ExecError::Wait { source })?,
                Err(_) => {
                    if let Err(source) = child.start_kill() {
                        return Err(ExecError::Wait { source });
                    }
                    let _ = child
                        .wait()
                        .await
                        .map_err(|source| ExecError::Wait { source })?;

                    let stdout = stdout_task
                        .await
                        .map_err(|source| ExecError::Join { source })?
                        .map_err(|source| ExecError::Capture { source })?;
                    let stderr = stderr_task
                        .await
                        .map_err(|source| ExecError::Join { source })?
                        .map_err(|source| ExecError::Capture { source })?;

                    return Err(ExecError::TimedOut {
                        timeout,
                        stdout: String::from_utf8_lossy(&stdout).into_owned(),
                        stderr: String::from_utf8_lossy(&stderr).into_owned(),
                    });
                }
            }
        } else {
            child
                .wait()
                .await
                .map_err(|source| ExecError::Wait { source })?
        };

        let stdout = stdout_task
            .await
            .map_err(|source| ExecError::Join { source })?
            .map_err(|source| ExecError::Capture { source })?;
        let stderr = stderr_task
            .await
            .map_err(|source| ExecError::Join { source })?
            .map_err(|source| ExecError::Capture { source })?;

        Ok(ExecutionResult {
            exit_code: status.code(),
            stdout: String::from_utf8_lossy(&stdout).into_owned(),
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }
}
