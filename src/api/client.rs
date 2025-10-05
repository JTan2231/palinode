use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::Mutex;

use crate::api::{
    CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest,
    ListSandboxesRequest, RunOutcome, RunRequest, SandboxListResponse, SandboxRequest,
    SandboxResponse, SandboxSummary, StatusRequest, StatusResponse,
};
use crate::daemon::supervisor::SandboxSupervisor;
use crate::util::result::{PalinodeError, PalinodeResult};

/// High-level interface for orchestrating sandboxes, independent of transport.
#[async_trait]
pub trait Client: Send + Sync {
    async fn run_once(&self, request: RunRequest) -> PalinodeResult<RunOutcome>;
    async fn create(&self, request: CreateSandboxRequest) -> PalinodeResult<StatusResponse>;
    async fn exec_in_sandbox(&self, request: ExecInSandboxRequest) -> PalinodeResult<RunOutcome>;
    async fn destroy(&self, request: DestroySandboxRequest) -> PalinodeResult<()>;
    async fn status(&self, request: StatusRequest) -> PalinodeResult<StatusResponse>;
    async fn cancel(&self, request: CancelSandboxRequest) -> PalinodeResult<RunOutcome>;
    /// Retrieve sandboxes ordered by creation time (newest first). When
    /// `request.include_destroyed` is `false` only active sandboxes are
    /// returned.
    async fn list_sandboxes(
        &self,
        request: ListSandboxesRequest,
    ) -> PalinodeResult<Vec<SandboxSummary>>;

    /// Convenience helper returning all active sandboxes ordered by creation time.
    async fn list_all_sandboxes(&self) -> PalinodeResult<Vec<SandboxSummary>> {
        self.list_sandboxes(ListSandboxesRequest::default()).await
    }
}

/// Simple socket-backed client that will eventually issue JSON messages to the daemon.
pub struct SocketClient {
    socket_path: PathBuf,
}

impl SocketClient {
    pub fn new<P: AsRef<Path>>(socket_path: P) -> Self {
        SocketClient {
            socket_path: socket_path.as_ref().to_path_buf(),
        }
    }

    async fn send_request(&self, request: &SandboxRequest) -> PalinodeResult<SandboxResponse> {
        let mut stream = UnixStream::connect(&self.socket_path).await?;
        let payload = serde_json::to_vec(request)?;
        if payload.len() > u32::MAX as usize {
            return Err(PalinodeError::Message(
                "request too large for framing protocol".into(),
            ));
        }

        let len = payload.len() as u32;
        stream.write_all(&len.to_be_bytes()).await?;
        stream.write_all(&payload).await?;
        stream.flush().await?;

        let mut len_buf = [0_u8; 4];
        stream.read_exact(&mut len_buf).await?;
        let resp_len = u32::from_be_bytes(len_buf) as usize;
        let mut resp_buf = vec![0_u8; resp_len];
        stream.read_exact(&mut resp_buf).await?;
        let response = serde_json::from_slice(&resp_buf)?;
        Ok(response)
    }
}

#[async_trait]
impl Client for SocketClient {
    async fn run_once(&self, request: RunRequest) -> PalinodeResult<RunOutcome> {
        let request = SandboxRequest::RunOnce(request);
        match self.send_request(&request).await? {
            SandboxResponse::RunOnce(outcome) => Ok(outcome),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn create(&self, request: CreateSandboxRequest) -> PalinodeResult<StatusResponse> {
        let request = SandboxRequest::Create(request);
        match self.send_request(&request).await? {
            SandboxResponse::Status(status) => Ok(status),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn exec_in_sandbox(&self, request: ExecInSandboxRequest) -> PalinodeResult<RunOutcome> {
        let request = SandboxRequest::Exec(request);
        match self.send_request(&request).await? {
            SandboxResponse::Exec(outcome) => Ok(outcome),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn destroy(&self, request: DestroySandboxRequest) -> PalinodeResult<()> {
        let request = SandboxRequest::Destroy(request);
        match self.send_request(&request).await? {
            SandboxResponse::Ack(_) => Ok(()),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn status(&self, request: StatusRequest) -> PalinodeResult<StatusResponse> {
        let request = SandboxRequest::Status(request);
        match self.send_request(&request).await? {
            SandboxResponse::Status(status) => Ok(status),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn cancel(&self, request: CancelSandboxRequest) -> PalinodeResult<RunOutcome> {
        let request = SandboxRequest::Cancel(request);
        match self.send_request(&request).await? {
            SandboxResponse::Exec(outcome) => Ok(outcome),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }

    async fn list_sandboxes(
        &self,
        request: ListSandboxesRequest,
    ) -> PalinodeResult<Vec<SandboxSummary>> {
        let request = SandboxRequest::ListSandboxes(request);
        match self.send_request(&request).await? {
            SandboxResponse::ListSandboxes(SandboxListResponse { sandboxes }) => Ok(sandboxes),
            SandboxResponse::Error(err) => Err(err.into()),
            other => Err(PalinodeError::Message(format!(
                "unexpected response from daemon: {other:?}"
            ))),
        }
    }
}

/// In-process client that bypasses the socket and directly interacts with the supervisor.
///
/// # Examples
/// ```
/// # use std::sync::Arc;
/// # use tokio::runtime::Builder;
/// # use palinode::api::client::{Client, InProcessClient};
/// # use palinode::api::{
/// #     CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest, ListSandboxesRequest,
/// #     RunRequest, StatusRequest,
/// # };
/// # use palinode::daemon::config::DaemonConfig;
/// # use palinode::daemon::SandboxSupervisor;
/// # let result = Builder::new_current_thread()
/// #     .enable_all()
/// #     .build()
/// #     .unwrap()
/// #     .block_on(async move {
/// #         let config = DaemonConfig::default();
/// #         config.prepare().await?;
/// #         let supervisor = Arc::new(SandboxSupervisor::new(config));
/// #         let client = InProcessClient::new(supervisor);
/// #
/// #         let run_request = RunRequest {
/// #             image: "ignored".into(),
/// #             command: vec![
/// #                 "/bin/sh".into(),
/// #                 "-c".into(),
/// #                 "echo run_once example".into(),
/// #             ],
/// #             environment: Vec::new(),
/// #             limits: Default::default(),
/// #             timeout_secs: Some(5),
/// #             policy: Default::default(),
/// #         };
/// #         let outcome = client.run_once(run_request).await?;
/// #         assert_eq!(outcome.exit_code, Some(0));
/// #
/// #         let status = client
/// #             .create(CreateSandboxRequest {
/// #                 image: "ignored".into(),
/// #                 limits: Default::default(),
/// #                 ttl_secs: None,
/// #                 policy: Default::default(),
/// #             })
/// #             .await?;
/// #
/// #         let exec = client
/// #             .exec_in_sandbox(ExecInSandboxRequest {
/// #                 sandbox_id: status.sandbox_id,
/// #                 command: vec![
/// #                     "/bin/sh".into(),
/// #                     "-c".into(),
/// #                     "echo persistent example".into(),
/// #                 ],
/// #                 environment: Vec::new(),
/// #                 timeout_secs: Some(5),
/// #                 cwd: None,
/// #             })
/// #             .await?;
/// #         assert_eq!(exec.exit_code, Some(0));
/// #
/// #         let _status = client
/// #             .status(StatusRequest {
/// #                 sandbox_id: status.sandbox_id,
/// #             })
/// #             .await?;
/// #
/// #         let listings = client
/// #             .list_sandboxes(ListSandboxesRequest::default())
/// #             .await?;
/// #         assert!(!listings.is_empty());
/// #         let first = &listings[0];
/// #         assert!(first.created_at.is_some());
/// #         assert!(first.last_updated.is_some());
/// #
/// #         client
/// #             .destroy(DestroySandboxRequest {
/// #                 sandbox_id: status.sandbox_id,
/// #                 reason: Some("docs".into()),
/// #             })
/// #             .await?;
/// #         Ok::<(), palinode::PalinodeError>(())
/// #     });
/// # result.unwrap();
/// ```
pub struct InProcessClient {
    supervisor: Arc<SandboxSupervisor>,
    state: Mutex<()>,
}

impl InProcessClient {
    pub fn new(supervisor: Arc<SandboxSupervisor>) -> Self {
        InProcessClient {
            supervisor,
            state: Mutex::new(()),
        }
    }
}

#[async_trait]
impl Client for InProcessClient {
    async fn run_once(&self, request: RunRequest) -> PalinodeResult<RunOutcome> {
        let _guard = self.state.lock().await;
        let outcome = self.supervisor.run_once(request).await?;
        Ok(outcome)
    }

    async fn create(&self, request: CreateSandboxRequest) -> PalinodeResult<StatusResponse> {
        let _guard = self.state.lock().await;
        let status = self.supervisor.create(request).await?;
        Ok(status)
    }

    async fn exec_in_sandbox(&self, request: ExecInSandboxRequest) -> PalinodeResult<RunOutcome> {
        let _guard = self.state.lock().await;
        let outcome = self.supervisor.exec_in_sandbox(request).await?;
        Ok(outcome)
    }

    async fn destroy(&self, request: DestroySandboxRequest) -> PalinodeResult<()> {
        let _guard = self.state.lock().await;
        self.supervisor.destroy(request).await?;
        Ok(())
    }

    async fn status(&self, request: StatusRequest) -> PalinodeResult<StatusResponse> {
        let _guard = self.state.lock().await;
        let status = self.supervisor.status(request).await?;
        Ok(status)
    }

    async fn list_sandboxes(
        &self,
        request: ListSandboxesRequest,
    ) -> PalinodeResult<Vec<SandboxSummary>> {
        let _guard = self.state.lock().await;
        let sandboxes = self.supervisor.list_sandboxes(request).await?;
        Ok(sandboxes)
    }

    async fn cancel(&self, request: CancelSandboxRequest) -> PalinodeResult<RunOutcome> {
        let _guard = self.state.lock().await;
        let outcome = self.supervisor.cancel(request).await?;
        Ok(outcome)
    }
}
