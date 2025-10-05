# S1-P — Persistent Sandbox Mode

Context
- Snapshot T+6: Ephemeral run_once implemented over both InProcess and Socket clients. No persistent contexts yet.

Goal
- Provide Create → Ready → Exec (repeatable, sequential) → Destroy lifecycle with clear Status/Events. Works via library and socket.

Acceptance Criteria
- Create: returns sandbox_id and initial Status=Ready. Fails fast on invalid image/policy.
- ExecInSandbox: runs commands sequentially within the same sandbox; rejects parallel execs with a clear error. Supports per-exec timeout. Captures stdout/stderr and exit_code/execution reason mapping like run_once.
- Status: returns phase (Ready/Running/Teardown/Finished/Errored) and last N exec outcomes. Streaming events optional in MVP but status must reflect current/last state.
- Destroy: idempotent; cleans process tree/resources/work dir. Subsequent Status returns Finished or NotFound.
- Parity: Available via InProcessClient and SocketClient. Socket API wires to daemon supervisor.

UX/Surface
- API: Extend SandboxRequest/Response to include Create, ExecInSandbox, Destroy, Status responses with necessary fields. Keep wire payloads JSON framed by existing length-prefixed protocol.
- CLI: sandboxctl create/exec/status/destroy; integrates with socket by default.

Open Trade Space
- Resident agent vs per-exec runtime spawning inside a namespace. Choose based on simplicity and observability for MVP.

Anchors
- Files: src/api/mod.rs (types), src/daemon/supervisor.rs (registry/sequencing), src/daemon/runtime.rs, src/api/socket.rs (request routing), src/api/client.rs (client methods), src/bin/sandboxd.rs & sandboxctl.rs (CLI), src/teardown.rs.
