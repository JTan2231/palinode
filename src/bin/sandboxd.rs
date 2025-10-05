use palinode::daemon;
use palinode::logging;

#[tokio::main]
async fn main() {
    logging::init_logging();

    if let Err(err) = daemon::run_daemon().await {
        eprintln!("sandboxd failed: {err}");
    }
}
