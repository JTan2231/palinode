use std::path::PathBuf;
use std::sync::Arc;

use clap::{Args, Parser, Subcommand};
use palinode::api::client::{Client, InProcessClient, SocketClient};
use palinode::api::{
    CancelSandboxRequest, CreateSandboxRequest, DestroySandboxRequest, ExecInSandboxRequest,
    ListSandboxesRequest, ResourceLimits, RunOutcome, RunRequest, SandboxId, SandboxSummary,
    StatusRequest, StatusResponse,
};
use palinode::daemon::config::DaemonConfig;
use palinode::daemon::SandboxSupervisor;
use palinode::logging;
use palinode::{PalinodeError, PalinodeResult};

#[derive(Parser)]
#[command(name = "sandboxctl", version, about = "Control Palinode sandboxes")]
struct Cli {
    /// Override the socket path used to reach the daemon.
    #[arg(long = "socket", value_name = "PATH")]
    socket: Option<PathBuf>,

    /// Use the in-process client rather than connecting to the daemon.
    #[arg(long = "in-process")]
    in_process: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(name = "run-once", about = "Run a single command in a fresh sandbox")]
    RunOnce(RunOnceArgs),
    #[command(name = "create", about = "Create a persistent sandbox")]
    Create(CreateArgs),
    #[command(name = "exec", about = "Execute a command inside a persistent sandbox")]
    Exec(ExecArgs),
    #[command(name = "status", about = "Query sandbox status")]
    Status(StatusArgs),
    #[command(name = "destroy", about = "Destroy a sandbox")]
    Destroy(DestroyArgs),
    #[command(name = "list", about = "List active sandboxes")]
    List(ListArgs),
    #[command(name = "cancel", about = "Cancel an in-flight sandbox command")]
    Cancel(CancelArgs),
}

#[derive(Args, Clone, Default)]
struct LimitArgs {
    /// CPU cores allocated to the sandbox (fractional allowed).
    #[arg(long = "cpu")]
    cpu: Option<f32>,

    /// Memory limit (e.g. 512M, 1G).
    #[arg(long = "memory", value_name = "BYTES")]
    memory: Option<String>,

    /// Maximum number of processes.
    #[arg(long = "pids")]
    pids: Option<u64>,
}

impl LimitArgs {
    fn to_limits(&self) -> PalinodeResult<ResourceLimits> {
        let memory_bytes = match self.memory.as_deref() {
            Some(raw) => Some(parse_memory(raw)?),
            None => None,
        };

        Ok(ResourceLimits {
            cpu_cores: self.cpu,
            memory_bytes,
            pids_max: self.pids,
        })
    }
}

#[derive(Args, Clone)]
struct RunOnceArgs {
    #[arg(long)]
    image: String,

    #[command(flatten)]
    limits: LimitArgs,

    #[arg(long)]
    timeout: Option<u64>,

    #[arg(long = "env", value_name = "KEY=VALUE")]
    env: Vec<String>,

    #[arg(required = true, last = true, value_name = "COMMAND")]
    command: Vec<String>,
}

#[derive(Args, Clone)]
struct CreateArgs {
    #[arg(long)]
    image: String,

    #[command(flatten)]
    limits: LimitArgs,

    #[arg(long = "ttl", value_name = "SECONDS")]
    ttl: Option<u64>,
}

#[derive(Args, Clone)]
struct ExecArgs {
    #[arg(value_name = "SANDBOX_ID")]
    sandbox: SandboxId,

    #[arg(long)]
    timeout: Option<u64>,

    #[arg(long = "cwd")]
    cwd: Option<String>,

    #[arg(long = "env", value_name = "KEY=VALUE")]
    env: Vec<String>,

    #[arg(required = true, last = true, value_name = "COMMAND")]
    command: Vec<String>,
}

#[derive(Args, Clone)]
struct StatusArgs {
    #[arg(value_name = "SANDBOX_ID")]
    sandbox: SandboxId,
}

#[derive(Args, Clone)]
struct DestroyArgs {
    #[arg(value_name = "SANDBOX_ID")]
    sandbox: SandboxId,

    #[arg(long)]
    reason: Option<String>,
}

#[derive(Args, Clone)]
struct CancelArgs {
    #[arg(value_name = "SANDBOX_ID")]
    sandbox: SandboxId,
}

#[derive(Args, Clone, Default)]
struct ListArgs {
    /// Include destroyed sandboxes in the output.
    #[arg(long = "all")]
    all: bool,

    /// Emit output in JSON format.
    #[arg(long = "json")]
    json: bool,

    /// Print only sandbox identifiers.
    #[arg(short = 'q', long = "quiet")]
    quiet: bool,
}

#[tokio::main]
async fn main() {
    logging::init_logging();

    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        eprintln!("sandboxctl failed: {err}");
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> PalinodeResult<()> {
    let client = initialise_client(&cli).await?;

    match cli.command {
        Command::RunOnce(args) => handle_run_once(&client, args).await?,
        Command::Create(args) => handle_create(&client, args).await?,
        Command::Exec(args) => handle_exec(&client, args).await?,
        Command::Status(args) => handle_status(&client, args).await?,
        Command::Destroy(args) => handle_destroy(&client, args).await?,
        Command::List(args) => handle_list(&client, args).await?,
        Command::Cancel(args) => handle_cancel(&client, args).await?,
    }

    Ok(())
}

async fn initialise_client(cli: &Cli) -> PalinodeResult<Arc<dyn Client>> {
    if cli.in_process {
        let config = DaemonConfig::default();
        config.prepare().await?;
        let supervisor = Arc::new(SandboxSupervisor::new(config));
        Ok(Arc::new(InProcessClient::new(supervisor)) as Arc<dyn Client>)
    } else {
        let socket_path = cli
            .socket
            .clone()
            .unwrap_or_else(|| DaemonConfig::default().socket_path);
        Ok(Arc::new(SocketClient::new(socket_path)) as Arc<dyn Client>)
    }
}

async fn handle_run_once(client: &Arc<dyn Client>, args: RunOnceArgs) -> PalinodeResult<()> {
    let environment = parse_env_pairs(&args.env)?;
    let request = RunRequest {
        image: args.image,
        command: args.command,
        environment,
        limits: args.limits.to_limits()?,
        timeout_secs: args.timeout,
        policy: Default::default(),
    };

    let outcome = client.run_once(request).await?;
    print_run_outcome(&outcome);
    Ok(())
}

async fn handle_create(client: &Arc<dyn Client>, args: CreateArgs) -> PalinodeResult<()> {
    let request = CreateSandboxRequest {
        image: args.image,
        limits: args.limits.to_limits()?,
        ttl_secs: args.ttl,
        policy: Default::default(),
    };

    let status = client.create(request).await?;
    print_status(&status);
    Ok(())
}

async fn handle_exec(client: &Arc<dyn Client>, args: ExecArgs) -> PalinodeResult<()> {
    let environment = parse_env_pairs(&args.env)?;
    let request = ExecInSandboxRequest {
        sandbox_id: args.sandbox,
        command: args.command,
        environment,
        timeout_secs: args.timeout,
        cwd: args.cwd,
    };

    let outcome = client.exec_in_sandbox(request).await?;
    print_run_outcome(&outcome);
    Ok(())
}

async fn handle_status(client: &Arc<dyn Client>, args: StatusArgs) -> PalinodeResult<()> {
    let status = client
        .status(StatusRequest {
            sandbox_id: args.sandbox,
        })
        .await?;
    print_status(&status);
    Ok(())
}

async fn handle_destroy(client: &Arc<dyn Client>, args: DestroyArgs) -> PalinodeResult<()> {
    client
        .destroy(DestroySandboxRequest {
            sandbox_id: args.sandbox,
            reason: args.reason,
        })
        .await?;
    println!("sandbox {} destroyed", args.sandbox);
    Ok(())
}

async fn handle_cancel(client: &Arc<dyn Client>, args: CancelArgs) -> PalinodeResult<()> {
    let outcome = client
        .cancel(CancelSandboxRequest {
            sandbox_id: args.sandbox,
        })
        .await?;
    println!("cancelled sandbox command in {}", args.sandbox);
    print_run_outcome(&outcome);
    Ok(())
}

async fn handle_list(client: &Arc<dyn Client>, args: ListArgs) -> PalinodeResult<()> {
    if args.json && args.quiet {
        return Err(PalinodeError::Message(
            "--json and --quiet are mutually exclusive".into(),
        ));
    }

    let request = ListSandboxesRequest {
        include_destroyed: args.all,
    };
    let sandboxes = client.list_sandboxes(request).await?;

    if args.json {
        let json = serde_json::to_string_pretty(&sandboxes)?;
        println!("{}", json);
        return Ok(());
    }

    if args.quiet {
        for summary in sandboxes {
            println!("{}", summary.sandbox_id);
        }
        return Ok(());
    }

    print_sandbox_table(&sandboxes);
    Ok(())
}

fn print_sandbox_table(sandboxes: &[SandboxSummary]) {
    println!(
        "{:<37} {:<14} {:<8} {:<20} {:<20} {}",
        "ID", "PHASE", "AGE", "CREATED", "UPDATED", "DESC"
    );
    for summary in sandboxes {
        let id = summary.sandbox_id.to_string();
        let phase = format!("{:?}", summary.phase);
        let age = format_age(summary.age_secs);
        let created = summary.created_at.as_deref().unwrap_or("--");
        let updated = summary.last_updated.as_deref().unwrap_or("--");
        let desc = summary
            .descriptor
            .as_deref()
            .unwrap_or_else(|| summary.log_path.as_deref().unwrap_or("--"));
        println!(
            "{:<37} {:<14} {:<8} {:<20} {:<20} {}",
            id, phase, age, created, updated, desc
        );
    }
}

fn format_age(age_secs: Option<u64>) -> String {
    let Some(mut secs) = age_secs else {
        return "--".into();
    };

    let hours = secs / 3600;
    secs %= 3600;
    let minutes = secs / 60;
    let seconds = secs % 60;

    if hours > 0 {
        format!("{}h{:02}m", hours, minutes)
    } else if minutes > 0 {
        format!("{}m{:02}s", minutes, seconds)
    } else {
        format!("{}s", seconds)
    }
}

fn parse_env_pairs(vars: &[String]) -> PalinodeResult<Vec<(String, String)>> {
    let mut pairs = Vec::with_capacity(vars.len());
    for raw in vars {
        let (key, value) = raw
            .split_once('=')
            .ok_or_else(|| PalinodeError::Message(format!("invalid env var: {raw}")))?;
        if key.is_empty() {
            return Err(PalinodeError::Message(format!(
                "invalid env var key in '{raw}'"
            )));
        }
        pairs.push((key.to_string(), value.to_string()));
    }
    Ok(pairs)
}

fn parse_memory(raw: &str) -> PalinodeResult<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PalinodeError::Message(
            "memory value cannot be empty".into(),
        ));
    }

    let (value_part, multiplier) = match trimmed.chars().last() {
        Some(suffix) if suffix.is_ascii_alphabetic() => {
            let digits = &trimmed[..trimmed.len() - 1];
            let factor = match suffix.to_ascii_uppercase() {
                'K' => 1024,
                'M' => 1024_u64.pow(2),
                'G' => 1024_u64.pow(3),
                'T' => 1024_u64.pow(4),
                other => {
                    return Err(PalinodeError::Message(format!(
                        "unsupported memory suffix '{other}'"
                    )))
                }
            };
            (digits, factor)
        }
        _ => (trimmed, 1),
    };

    let value = value_part
        .trim()
        .parse::<u64>()
        .map_err(|_| PalinodeError::Message(format!("invalid memory value '{raw}'")))?;
    Ok(value * multiplier)
}

fn print_run_outcome(outcome: &RunOutcome) {
    println!("sandbox: {}", outcome.sandbox_id);
    if let Some(path) = &outcome.log_path {
        println!("log: {path}");
    }
    match outcome.exit_code {
        Some(code) => println!("exit: {code}"),
        None => println!("exit: <none>"),
    }
    if let Some(reason) = &outcome.reason {
        println!("reason: {reason:?}");
    }
    if outcome.metrics.total_duration_ms > 0 {
        println!(
            "timings: exec={}ms teardown={}ms total={}ms",
            outcome.metrics.execution_duration_ms,
            outcome.metrics.teardown_duration_ms,
            outcome.metrics.total_duration_ms
        );
    }
    if !outcome.stdout.trim().is_empty() {
        println!("stdout:\n{}", outcome.stdout);
    }
    if !outcome.stderr.trim().is_empty() {
        eprintln!("stderr:\n{}", outcome.stderr);
    }
}

fn print_status(status: &StatusResponse) {
    println!("sandbox: {}", status.sandbox_id);
    println!("phase: {:?}", status.phase);
    if let Some(path) = &status.log_path {
        println!("log: {path}");
    }
    if let Some(created) = &status.created_at {
        println!("created_at: {created}");
    }
    if let Some(updated) = &status.last_updated {
        println!("last_updated: {updated}");
    }
    if let Some(ttl) = status.ttl_remaining_secs {
        println!("ttl_remaining_secs: {ttl}");
    }
    if let Some(age) = status.age_secs {
        println!("age_secs: {age}");
    }
    if let Some(last) = &status.last_exit {
        println!(
            "last_exit: exit={:?} reason={:?}",
            last.exit_code, last.reason
        );
    }
    println!("recent_executions: {}", status.recent_executions.len());
}
