use std::sync::Arc;

use palinode::api::client::{Client, InProcessClient};
use palinode::api::RunRequest;
use palinode::daemon::config::DaemonConfig;
use palinode::daemon::SandboxSupervisor;
use palinode::PalinodeResult;

#[tokio::main]
async fn main() -> PalinodeResult<()> {
    // Spin up an in-process supervisor so the example can run without a daemon.
    let config = DaemonConfig::default();
    config.prepare().await?;
    let supervisor = Arc::new(SandboxSupervisor::new(config));
    let client = InProcessClient::new(supervisor);

    let request = RunRequest {
        image: "library/busybox:latest".into(),
        command: vec![
            "/bin/sh".into(),
            "-c".into(),
            "echo hello from palinode".into(),
        ],
        environment: Vec::new(),
        limits: Default::default(),
        timeout_secs: Some(5),
        policy: Default::default(),
    };

    let outcome = client.run_once(request).await?;
    println!(
        "sandbox {} exited {:?}",
        outcome.sandbox_id, outcome.exit_code
    );
    if let Some(path) = outcome.log_path {
        println!("log path: {path}");
    }
    println!("stdout: {}", outcome.stdout.trim());
    Ok(())
}
