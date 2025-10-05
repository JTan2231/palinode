Update (T+4): Honor timeout semantics end-to-end; reflect phase logging; keep parity with InProcessClient.

- Socket protocol MVP must transmit timeout_secs and map Timeout to exit_code=None, reason=Timeout with partial stdout/err. Acceptance: long-running command via socket times out at requested deadline; daemon ensures teardown runs.
- Eventual phase visibility:
  - Plan for optional phase event stream over the same socket (later); for now, ensure phases are logged on server side and can be correlated by sandbox_id in responses.
- Error mapping consistency:
  - Ensure spawn failures and non-zero exits map to ReasonCode::ExecFailed identically to in-process path. Acceptance: parity tests cover spawn error and non-zero exit cases.
- Tests:
  - Integration tests that start sandboxd, run run_once over socket with: success, non-zero exit, timeout, and spawn failure. Compare RunOutcome to InProcessClient results (modulo sandbox_id).

---


---
Update (T+6)

Progress
- Implemented framed JSON over UNIX socket with length-prefixed protocol.
- Socket server binds, accepts connections, and handles RunOnce requests by delegating to SupervisorRuntime.
- SocketClient implemented; parity tests compare Socket vs InProcess run_once outcomes and invalid-request errors.
- Socket file cleanup ensured on server shutdown via Drop guard.

Next Increments
- Implement Status action over socket, and extend routing for future Create/Exec/Destroy.
- Define protocol versioning and error mapping contract; include ReasonCode coverage table.
- Add graceful shutdown and backpressure handling (connection limit, timeouts) and socket permissions/umask guidance.
- Wire binaries: sandboxd runs the server; sandboxctl invokes SocketClient.
- Add end-to-end tests invoking binaries and asserting parity with library path.


---


---
Next steps (T+8):
- Socket server: implement handlers for Create, Exec, Status, Destroy; keep length-prefixed framed JSON protocol; propagate structured errors.
- Daemon binary (sandboxd): wire config + socket server startup/shutdown; ensure socket path cleanup on SIGINT/SIGTERM.
- CLI (sandboxctl): add thin commands for run-once and status to exercise daemon.
Acceptance: manual E2E via CLI for run-once; automated tests cover transport parity for persistent actions.

---

---
Update (T+9): Add ListSandboxes RPC and routing to daemon server.

Scope
- Extend JSON-framed socket protocol with ListSandboxes request/response carrying sandbox summaries (id, phase, created_at, descriptor).
- Server: non-blocking handler that snapshots current registry and returns consistent view.
- Ordering: default by created_at ascending; stable across clients.

Acceptance
- Socket server responds to ListSandboxes with HTTP-agnostic success envelope and zero or more summaries.
- When no sandboxes exist, returns empty list (not error).
- Round-trip tested alongside Status/Create/Exec/Destroy parity.


---


---
T+10 update — Persistent routing shipped

Completed:
- UNIX socket server handles RunOnce, Create, Exec, Destroy, Status.
- Error mapping extended: NotFound, ConcurrentExec, Gone (Destroyed), TtlExpired.
- Drop guard for socket file; tests cover persistent lifecycle via socket.

Next:
- Implement ListSandboxes RPC with stable ordering and snapshot semantics; empty/non-empty acceptance.
- Document wire protocol framing and versioning note in rustdoc.
- Daemon binary: ensure sandboxd boot path spins the socket server with config/env; add smoke test.


---

Note (T+10): See todo_orchestration_api_and_daemon.md for up-to-date acceptance and next steps. This file is a pointer to avoid divergence.

---

