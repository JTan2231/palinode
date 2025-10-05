use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Duration;

use std::process::Stdio;
use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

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
    #[error("command cancelled by caller")]
    Cancelled { stdout: String, stderr: String },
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
        cancel: Option<CancellationToken>,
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

        let timeout_duration = timeout;
        let mut wait_future = Box::pin(child.wait());
        let has_timeout = timeout_duration.is_some();
        let mut timeout_future: Pin<Box<dyn Future<Output = ()> + Send>> = match timeout_duration {
            Some(duration) => Box::pin(tokio::time::sleep(duration)),
            None => Box::pin(std::future::pending()),
        };
        let has_cancel = cancel.is_some();
        let mut cancel_future: Pin<Box<dyn Future<Output = ()> + Send>> = match cancel {
            Some(token) => Box::pin(async move {
                token.cancelled().await;
            }),
            None => Box::pin(std::future::pending()),
        };

        let status = tokio::select! {
            status = &mut wait_future => {
                status.map_err(|source| ExecError::Wait { source })?
            }
            _ = timeout_future.as_mut(), if has_timeout => {
                drop(wait_future);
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
                    timeout: timeout_duration.expect("timeout guard"),
                    stdout: String::from_utf8_lossy(&stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&stderr).into_owned(),
                });
            }
            _ = cancel_future.as_mut(), if has_cancel => {
                drop(wait_future);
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

                return Err(ExecError::Cancelled {
                    stdout: String::from_utf8_lossy(&stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&stderr).into_owned(),
                });
            }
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
