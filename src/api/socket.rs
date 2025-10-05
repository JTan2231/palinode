use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

use crate::api::{
    AckResponse, CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ErrorResponse,
    ExecInSandboxRequest, ListSandboxesRequest, RunRequest, SandboxListResponse, SandboxRequest,
    SandboxResponse, StatusRequest,
};
use crate::daemon::supervisor::{SandboxSupervisor, SupervisorError};
use crate::util::result::{PalinodeError, PalinodeResult};

const FRAME_LEN_BYTES: usize = 4;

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

    pub async fn run(self) -> PalinodeResult<()> {
        let socket_path = self.socket_path.clone();
        if tokio::fs::try_exists(&socket_path).await? {
            tokio::fs::remove_file(&socket_path).await?;
        }

        let listener = UnixListener::bind(&socket_path)?;
        let _cleanup = SocketCleanup::new(socket_path); // ensures socket file removed on shutdown

        tracing::info!(path = %self.socket_path.display(), "sandboxd socket server starting");

        loop {
            let (stream, _) = listener.accept().await?;
            let supervisor = self.supervisor.clone();
            tokio::spawn(async move {
                if let Err(err) = handle_connection(stream, supervisor).await {
                    tracing::warn!(error = %err, "socket connection failed");
                }
            });
        }
    }

    pub fn supervisor(&self) -> &Arc<SandboxSupervisor> {
        &self.supervisor
    }
}

struct SocketCleanup {
    path: PathBuf,
}

impl SocketCleanup {
    fn new(path: PathBuf) -> Self {
        SocketCleanup { path }
    }
}

impl Drop for SocketCleanup {
    fn drop(&mut self) {
        if self.path.exists() {
            if let Err(err) = std::fs::remove_file(&self.path) {
                tracing::warn!(
                    path = %self.path.display(),
                    error = %err,
                    "failed to remove socket file on cleanup"
                );
            }
        }
    }
}

async fn handle_connection(
    mut stream: UnixStream,
    supervisor: Arc<SandboxSupervisor>,
) -> PalinodeResult<()> {
    let request_bytes = read_frame(&mut stream).await?;
    let request: SandboxRequest = serde_json::from_slice(&request_bytes)?;

    let response = match request {
        SandboxRequest::RunOnce(run_request) => {
            handle_run_once(supervisor.clone(), run_request).await
        }
        SandboxRequest::Create(create) => handle_create(supervisor.clone(), create).await,
        SandboxRequest::Exec(exec) => handle_exec(supervisor.clone(), exec).await,
        SandboxRequest::Destroy(destroy) => handle_destroy(supervisor.clone(), destroy).await,
        SandboxRequest::Status(status) => handle_status(supervisor.clone(), status).await,
        SandboxRequest::ListSandboxes(list) => handle_list(supervisor.clone(), list).await,
        SandboxRequest::Cancel(cancel) => handle_cancel(supervisor.clone(), cancel).await,
    };

    let response_bytes = serde_json::to_vec(&response)?;
    write_frame(&mut stream, &response_bytes).await?;
    Ok(())
}

async fn handle_run_once(
    supervisor: Arc<SandboxSupervisor>,
    request: RunRequest,
) -> SandboxResponse {
    match supervisor.run_once(request).await {
        Ok(outcome) => SandboxResponse::RunOnce(outcome),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_create(
    supervisor: Arc<SandboxSupervisor>,
    request: CreateSandboxRequest,
) -> SandboxResponse {
    match supervisor.create(request).await {
        Ok(status) => SandboxResponse::Status(status),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_exec(
    supervisor: Arc<SandboxSupervisor>,
    request: ExecInSandboxRequest,
) -> SandboxResponse {
    match supervisor.exec_in_sandbox(request).await {
        Ok(outcome) => SandboxResponse::Exec(outcome),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_destroy(
    supervisor: Arc<SandboxSupervisor>,
    request: DestroySandboxRequest,
) -> SandboxResponse {
    let sandbox_id = request.sandbox_id;
    match supervisor.destroy(request).await {
        Ok(()) => SandboxResponse::Ack(AckResponse { sandbox_id }),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_status(
    supervisor: Arc<SandboxSupervisor>,
    request: StatusRequest,
) -> SandboxResponse {
    match supervisor.status(request).await {
        Ok(status) => SandboxResponse::Status(status),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_cancel(
    supervisor: Arc<SandboxSupervisor>,
    request: CancelSandboxRequest,
) -> SandboxResponse {
    match supervisor.cancel(request).await {
        Ok(outcome) => SandboxResponse::Exec(outcome),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

async fn handle_list(
    supervisor: Arc<SandboxSupervisor>,
    request: ListSandboxesRequest,
) -> SandboxResponse {
    match supervisor.list_sandboxes(request).await {
        Ok(sandboxes) => SandboxResponse::ListSandboxes(SandboxListResponse { sandboxes }),
        Err(err) => SandboxResponse::Error(supervisor_error_to_response(err)),
    }
}

fn supervisor_error_to_response(err: SupervisorError) -> ErrorResponse {
    match err {
        SupervisorError::Runtime(runtime_err) => runtime_err.into(),
    }
}

async fn read_frame(stream: &mut UnixStream) -> PalinodeResult<Vec<u8>> {
    let mut len_buf = [0_u8; FRAME_LEN_BYTES];
    stream.read_exact(&mut len_buf).await?;
    let length = u32::from_be_bytes(len_buf) as usize;
    let mut data = vec![0_u8; length];
    stream.read_exact(&mut data).await?;
    Ok(data)
}

async fn write_frame(stream: &mut UnixStream, payload: &[u8]) -> PalinodeResult<()> {
    if payload.len() > u32::MAX as usize {
        return Err(PalinodeError::Message(
            "payload too large for length-prefixed frame".to_string(),
        ));
    }

    let len = payload.len() as u32;
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(payload).await?;
    stream.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::client::{Client, InProcessClient, SocketClient};
    use crate::api::{
        CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest,
        ListSandboxesRequest, ReasonCode, SandboxPhase, StatusRequest,
    };
    use crate::daemon::config::DaemonConfig;
    use std::io::ErrorKind;

    fn test_config() -> DaemonConfig {
        let base = std::env::current_dir()
            .expect("current dir")
            .join("target")
            .join("socket-tests")
            .join(uuid::Uuid::new_v4().to_string());
        let socket = base.join("sock");
        DaemonConfig::new(socket, base)
    }

    async fn setup_supervisor() -> (Arc<SandboxSupervisor>, DaemonConfig) {
        let config = test_config();
        config.prepare().await.expect("config prepare succeeds");
        let supervisor = Arc::new(SandboxSupervisor::new(config.clone()));
        (supervisor, config)
    }

    fn spawn_server(server: SandboxdSocketServer) -> tokio::task::JoinHandle<PalinodeResult<()>> {
        tokio::spawn(async move { server.run().await })
    }

    async fn wait_for_socket(path: &std::path::Path) -> bool {
        const ATTEMPTS: usize = 100;
        for _ in 0..ATTEMPTS {
            if tokio::fs::try_exists(path)
                .await
                .expect("socket path existence check should succeed")
            {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        false
    }

    async fn cleanup(config: &DaemonConfig) {
        if config.state_dir.exists() {
            let _ = tokio::fs::remove_dir_all(&config.state_dir).await;
        }
    }

    fn build_run_request() -> RunRequest {
        RunRequest {
            image: "library/busybox:latest".into(),
            command: vec!["/bin/sh".into(), "-c".into(), "echo socket parity".into()],
            environment: Vec::new(),
            limits: Default::default(),
            timeout_secs: Some(5),
            policy: Default::default(),
        }
    }

    #[tokio::test]
    async fn run_once_over_socket_matches_inprocess_client() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor.clone());
        let server_task = spawn_server(server);

        // Allow listener to bind before connecting.
        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let socket_client = SocketClient::new(&config.socket_path);
        let inprocess_client = InProcessClient::new(supervisor);
        let request = build_run_request();

        let socket_outcome = socket_client
            .run_once(request.clone())
            .await
            .expect("socket run_once should succeed");
        let inprocess_outcome = inprocess_client
            .run_once(request)
            .await
            .expect("in-process run_once should succeed");

        assert_eq!(socket_outcome.exit_code, inprocess_outcome.exit_code);
        assert_eq!(socket_outcome.reason, inprocess_outcome.reason);
        assert_eq!(socket_outcome.stdout, inprocess_outcome.stdout);
        assert_eq!(socket_outcome.stderr, inprocess_outcome.stderr);

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn socket_client_surfaces_invalid_requests() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor);
        let server_task = spawn_server(server);

        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let client = SocketClient::new(&config.socket_path);
        let mut request = build_run_request();
        request.command.clear();

        let err = client
            .run_once(request)
            .await
            .expect_err("invalid request should fail");
        assert!(err.to_string().contains("run_once command is empty"));

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn persistent_lifecycle_via_socket_client() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor);
        let server_task = spawn_server(server);

        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let client = SocketClient::new(&config.socket_path);
        let status = client
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: Some(30),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        assert_eq!(status.phase, SandboxPhase::Ready);

        let exec_outcome = client
            .exec_in_sandbox(ExecInSandboxRequest {
                sandbox_id: status.sandbox_id,
                command: vec![
                    "/bin/sh".into(),
                    "-c".into(),
                    "echo socket persistent".into(),
                ],
                environment: Vec::new(),
                timeout_secs: Some(5),
                cwd: None,
            })
            .await
            .expect("exec should succeed");

        assert_eq!(exec_outcome.exit_code, Some(0));

        let status_after = client
            .status(StatusRequest {
                sandbox_id: status.sandbox_id,
            })
            .await
            .expect("status should succeed");

        assert_eq!(status_after.phase, SandboxPhase::Ready);
        assert_eq!(status_after.recent_executions.len(), 1);

        client
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: Some("cleanup".into()),
            })
            .await
            .expect("destroy should succeed");

        let err = client
            .destroy(DestroySandboxRequest {
                sandbox_id: status.sandbox_id,
                reason: Some("repeat".into()),
            })
            .await
            .expect_err("repeat destroy should fail");
        assert!(
            err.to_string().contains("sandbox"),
            "unexpected error message: {err}"
        );

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn list_sandboxes_parity_between_clients() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor.clone());
        let server_task = spawn_server(server);

        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let socket_client = SocketClient::new(&config.socket_path);
        let inprocess_client = InProcessClient::new(supervisor);

        let first = socket_client
            .create(CreateSandboxRequest {
                image: "image:first".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("socket create should succeed");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let second = socket_client
            .create(CreateSandboxRequest {
                image: "image:second".into(),
                limits: Default::default(),
                ttl_secs: None,
                policy: Default::default(),
            })
            .await
            .expect("second socket create should succeed");

        let socket_list = socket_client
            .list_sandboxes(ListSandboxesRequest::default())
            .await
            .expect("socket list should succeed");
        let inprocess_list = inprocess_client
            .list_sandboxes(ListSandboxesRequest::default())
            .await
            .expect("in-process list should succeed");

        assert_eq!(socket_list, inprocess_list, "list parity expected");
        assert_eq!(socket_list.len(), 2, "both sandboxes should appear");
        assert_eq!(socket_list[0].sandbox_id, second.sandbox_id);
        assert_eq!(socket_list[1].sandbox_id, first.sandbox_id);

        socket_client
            .destroy(DestroySandboxRequest {
                sandbox_id: first.sandbox_id,
                reason: Some("cleanup".into()),
            })
            .await
            .expect("destroy should succeed");

        let active_only = socket_client
            .list_sandboxes(ListSandboxesRequest::default())
            .await
            .expect("list after destroy should succeed");
        assert_eq!(active_only.len(), 1);
        assert_eq!(active_only[0].sandbox_id, second.sandbox_id);

        let include_destroyed = socket_client
            .list_sandboxes(ListSandboxesRequest {
                include_destroyed: true,
            })
            .await
            .expect("list with destroyed should succeed");
        assert_eq!(include_destroyed.len(), 2);
        assert_eq!(include_destroyed[0].sandbox_id, second.sandbox_id);
        assert_eq!(include_destroyed[1].phase, SandboxPhase::Destroyed);

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn ttl_expiry_propagates_reason_over_socket() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor);
        let server_task = spawn_server(server);

        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let socket_client = SocketClient::new(&config.socket_path);

        let status = socket_client
            .create(CreateSandboxRequest {
                image: "image:ttl".into(),
                limits: Default::default(),
                ttl_secs: Some(1),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let exec_err = socket_client
            .exec_in_sandbox(ExecInSandboxRequest {
                sandbox_id: status.sandbox_id,
                command: vec!["/bin/sh".into(), "-c".into(), "echo ttl".into()],
                environment: Vec::new(),
                timeout_secs: Some(1),
                cwd: None,
            })
            .await
            .expect_err("exec after ttl should fail");

        match exec_err {
            PalinodeError::Reasoned { reason, .. } => assert_eq!(reason, ReasonCode::TtlExpired),
            other => panic!("unexpected error: {other:?}"),
        }

        let status_err = socket_client
            .status(StatusRequest {
                sandbox_id: status.sandbox_id,
            })
            .await
            .expect_err("status after ttl should fail");

        match status_err {
            PalinodeError::Reasoned { reason, .. } => assert_eq!(reason, ReasonCode::TtlExpired),
            other => panic!("unexpected error: {other:?}"),
        }

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }

    #[tokio::test]
    async fn cancel_inflight_exec_via_socket() {
        let (supervisor, config) = setup_supervisor().await;
        let server = SandboxdSocketServer::new(config.socket_path.clone(), supervisor);
        let server_task = spawn_server(server);

        if !wait_for_socket(&config.socket_path).await {
            match server_task.await {
                Ok(Err(PalinodeError::Io(err))) if err.kind() == ErrorKind::PermissionDenied => {
                    eprintln!("skipping unix socket test due to sandbox restrictions: {err}");
                    cleanup(&config).await;
                    return;
                }
                Ok(result) => panic!("server exited before socket was ready: {result:?}"),
                Err(join_err) => panic!("server task join error: {join_err}"),
            }
        }

        let exec_client = SocketClient::new(&config.socket_path);
        let cancel_client = SocketClient::new(&config.socket_path);

        let status = exec_client
            .create(CreateSandboxRequest {
                image: "busybox:latest".into(),
                limits: Default::default(),
                ttl_secs: Some(60),
                policy: Default::default(),
            })
            .await
            .expect("create should succeed");

        let sandbox_id = status.sandbox_id;
        let exec_request = ExecInSandboxRequest {
            sandbox_id,
            command: vec!["/bin/sh".into(), "-c".into(), "sleep 5".into()],
            environment: Vec::new(),
            timeout_secs: Some(30),
            cwd: None,
        };

        let (exec_res, cancel_res) =
            tokio::join!(exec_client.exec_in_sandbox(exec_request), async {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                cancel_client
                    .cancel(CancelSandboxRequest { sandbox_id })
                    .await
            });

        let exec_outcome = exec_res.expect("exec should resolve");
        let cancel_outcome = cancel_res.expect("cancel should succeed");

        assert_eq!(exec_outcome.reason, Some(ReasonCode::Cancelled));
        assert_eq!(cancel_outcome.reason, Some(ReasonCode::Cancelled));

        let cleanup_client = SocketClient::new(&config.socket_path);
        cleanup_client
            .destroy(DestroySandboxRequest {
                sandbox_id,
                reason: Some("cancel test".into()),
            })
            .await
            .expect("destroy should succeed");

        server_task.abort();
        let _ = server_task.await;
        cleanup(&config).await;
    }
}
