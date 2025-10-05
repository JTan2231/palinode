use std::sync::Arc;

use palinode::api::client::{Client, InProcessClient};
use palinode::api::{
    CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest, ListSandboxesRequest,
    RunRequest, StatusRequest,
};
use palinode::daemon::config::DaemonConfig;
use palinode::daemon::SandboxSupervisor;
use palinode::PalinodeResult;

#[tokio::main]
async fn main() -> PalinodeResult<()> {
    // Boot an in-process supervisor so the example can run without a daemon.
    let config = DaemonConfig::default();
    config.prepare().await?;
    let supervisor = Arc::new(SandboxSupervisor::new(config));
    let client = InProcessClient::new(supervisor);

    let run_once = client
        .run_once(RunRequest {
            image: "ignored".into(),
            command: vec!["/bin/sh".into(), "-c".into(), "echo persistent demo".into()],
            environment: Vec::new(),
            limits: Default::default(),
            timeout_secs: Some(5),
            policy: Default::default(),
        })
        .await?;
    println!("run_once exit: {:?}", run_once.exit_code);

    let status = client
        .create(CreateSandboxRequest {
            image: "ignored".into(),
            limits: Default::default(),
            ttl_secs: Some(30),
            policy: Default::default(),
        })
        .await?;
    println!("created sandbox {}", status.sandbox_id);

    let exec = client
        .exec_in_sandbox(ExecInSandboxRequest {
            sandbox_id: status.sandbox_id,
            command: vec![
                "/bin/sh".into(),
                "-c".into(),
                "echo exec inside sandbox".into(),
            ],
            environment: Vec::new(),
            timeout_secs: Some(5),
            cwd: None,
        })
        .await?;
    println!("exec exit: {:?}", exec.exit_code);

    let refreshed = client
        .status(StatusRequest {
            sandbox_id: status.sandbox_id,
        })
        .await?;
    println!("phase: {:?}", refreshed.phase);

    let sandboxes = client
        .list_sandboxes(ListSandboxesRequest::default())
        .await?;
    println!("active sandboxes: {}", sandboxes.len());
    for summary in &sandboxes {
        println!(
            "summary: {} created={} updated={}",
            summary.sandbox_id,
            summary.created_at.as_deref().unwrap_or("--"),
            summary.last_updated.as_deref().unwrap_or("--")
        );
    }

    client
        .destroy(DestroySandboxRequest {
            sandbox_id: status.sandbox_id,
            reason: Some("example complete".into()),
        })
        .await?;
    println!("sandbox {} destroyed", status.sandbox_id);

    Ok(())
}
