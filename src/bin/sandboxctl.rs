use palinode::api::client::SocketClient;
use palinode::api::RunRequest;
use palinode::logging;
use palinode::Client;

#[tokio::main]
async fn main() {
    logging::init_logging();

    let client = SocketClient::new(std::env::var("PALINODE_SOCKET_PATH").unwrap_or_else(|_| {
        palinode::daemon::config::DaemonConfig::default()
            .socket_path
            .display()
            .to_string()
    }));

    let request = RunRequest {
        image: "library/busybox:latest".into(),
        command: vec!["/bin/echo".into(), "hello from palinode".into()],
        environment: Vec::new(),
        limits: Default::default(),
        timeout_secs: None,
        policy: Default::default(),
    };

    match client.run_once(request).await {
        Ok(outcome) => {
            println!("sandbox {} stdout:\n{}", outcome.sandbox_id, outcome.stdout);
        }
        Err(err) => {
            eprintln!("sandboxctl failed to run sandbox: {err}");
        }
    }
}
