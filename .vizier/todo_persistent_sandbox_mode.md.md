# Persistent Sandbox Mode

Thread: Evolves S1 — MVP Sandbox Lifecycle (depends on SNAPSHOT T+4: run_once ephemeral path functional, create/destroy/status unimplemented)

Tension
- Users need a long-lived sandbox to run multiple shell commands across a stable environment without teardown between commands. Current system only supports one-shot execution and always tears down state.

Desired Behavior (Product Level)
- New lifecycle: Create → Ready → Exec (repeatable) → Destroy.
- After Create, the sandbox persists until Destroy; commands can be executed sequentially within the same sandbox context.
- Each Exec returns stdout, stderr, exit_code, and metrics without destroying the sandbox.
- Timeouts apply per Exec and do not terminate the sandbox.
- Concurrent Exec on the same sandbox is rejected with a clear error; no implicit queueing.
- Status surfaces sandbox phase and last command outcome; Destroy is idempotent and forcefully cleans up processes/resources.

Acceptance Criteria
1) API surface includes new request/response messages for CreateSandbox, ExecInSandbox, DestroySandbox, GetSandboxStatus; Rust client exposes these methods for both InProcess and Socket clients with parity.
2) Supervisor/runtime maintain a registry of active sandboxes, each with its own work dir and isolation context (even if host-exec for now); Exec targets a specific sandbox_id.
3) Successful Create returns sandbox_id and phase=Ready; Status reflects transitions; Exec while Ready moves phase to ExecRunning and then back to Ready with captured results.
4) Timeout in Exec returns reason=Timeout for the command and leaves sandbox in Ready; a stuck process is terminated as part of the exec timeout handling.
5) Destroy terminates any residual processes and removes work dir; subsequent Status/Exec returns Destroyed/NotFound accordingly.
6) CLI exposes: `sandboxctl create`, `sandboxctl exec <id> -- <cmd...>`, `sandboxctl status <id>`, `sandboxctl destroy <id>`.

Notes
- Implementation latitude: resident agent vs per-exec host process is undecided; we can emulate persistence via kept state and per-command processes initially, then evolve to a resident init.
- Observability: trace all operations with sandbox_id; store last N exec summaries in memory for Status.
