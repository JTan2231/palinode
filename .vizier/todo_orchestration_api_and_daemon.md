Thread: S6 — Orchestration Layer & API (depends on SNAPSHOT time T and S1-S5)

Goal
Expose a local control plane for create/run/destroy via a UNIX domain socket with JSON messages and stream stdout/err back to callers.

Product-Level Acceptance Criteria
- UNIX socket at /run/sandboxd.sock that accepts requests: create, run_once, destroy.
- run_once performs the full lifecycle and returns: {exit_code, stdout, stderr, metrics, reason?}.
- Support per-request timeouts and TTL; clean cancellation path kills sandbox and tears down state.
- Logs/metadata written to /var/lib/sandboxd/logs/<id>, including reasoned failures.

Pointer-Level Anchors
- Binary: src/bin/sandboxd.rs.
- Module: src/api.rs for request/response structs and socket server loop.

---
Update (library-first API alignment)

- Add requirement: Define a shared request/response model used by both the UNIX socket API and the in-crate Rust library surface to guarantee parity.
- Acceptance Criteria additions:
  - One canonical type set for create/run_once/destroy exposed publicly; socket messages are encoded forms of these types.
  - Programmatic calls (in-process) must exhibit identical semantics to socket-mediated calls, including timeouts/cancellation and returned artifacts.
- Anchor note:
  - Public types reside in lib crate (e.g., src/lib.rs or src/api/types.rs) and are consumed by both sandboxd and sandboxctl.


---

Update (T+2): Shared API types are in place under api/mod.rs; socket server stub exists (api/socket.rs). SocketClient transport returns not_implemented; no JSON handling or request loop.

Next Increments (Product-Level)
- Socket protocol MVP:
  - Implement a simple length-prefixed JSON RPC over UNIX socket using the canonical SandboxRequest/SandboxResponse types. Acceptance: sandboxctl can run_once via socket and receive a RunOutcome matching InProcessClient semantics.
- Daemon request loop:
  - sandboxd listens on configured socket, spawns per-connection handlers, validates requests, delegates to supervisor, and returns responses. Acceptance: concurrent run_once calls work; errors return ErrorResponse with ReasonCode.
- Parity checks:
  - Ensure responses from socket path equal library path for identical inputs. Acceptance: tests comparing RunOutcome structs for equality (modulo timestamps).
- Graceful shutdown & socket lifecycle:
  - Daemon cleans up stale socket on start and on exit; Acceptance: restarting sandboxd rebinds without manual cleanup.

Anchors
- api/socket.rs (server)
- api/client.rs (SocketClient::send_request)
- src/bin/sandboxd.rs (daemon main)
- src/bin/sandboxctl.rs (CLI using SocketClient)


---

Update (T+3): Library-first run_once is functional via InProcessClient; socket path remains unimplemented. Daemon config prepares socket/log/work dirs.

Next Increments (Product-Level) — aligned with current runtime:
- Socket protocol MVP (run_once only):
  - Implement length-prefixed JSON over UNIX socket for SandboxRequest::RunOnce and SandboxResponse::RunOnce. Acceptance: sandboxctl can issue run_once and receive stdout/err/exit_code/metrics matching InProcessClient.
- Daemon loop bootstrap:
  - Start accept loop in api/socket.rs using configured socket path; clean up stale socket on start; per-connection handler delegates to SandboxSupervisor::run_once. Acceptance: concurrent run_once calls succeed; errors return ErrorResponse with ReasonCode mapping from runtime.
- Parity test:
  - Add a test that runs the same RunRequest via InProcessClient and SocketClient (once implemented) and compares RunOutcome (excluding sandbox_id).


---


---
Update (T+7): RunOnce over socket COMPLETE; Expand to Status and wire binaries

Progress
- Length-prefixed JSON over UNIX socket implemented; server delegates RunOnce; client parity tests pass; socket file cleanup confirmed.

Next Increments (Product-Level)
- Add Status handler on server and client; return NotImplemented for Create/Destroy placeholders for now.
- Wire binaries:
  - sandboxd: start server using DaemonConfig; handle shutdown signals; log socket path.
  - sandboxctl: add `run-once` subcommand invoking SocketClient.
- Protocol notes: document versioning and ReasonCode mapping in api/mod.rs rustdoc.
- Operational hardening: set socket file mode/umask guidance; cap concurrent connections; add request read/write timeouts.
- E2E tests: spawn sandboxd in test, invoke sandboxctl run-once, compare output to InProcessClient.


---


---
Next steps (T+8):
- Socket server: implement handlers for Create, Exec, Status, Destroy; keep length-prefixed framed JSON protocol; propagate structured errors.
- Daemon binary (sandboxd): wire config + socket server startup/shutdown; ensure socket path cleanup on SIGINT/SIGTERM.
- CLI (sandboxctl): add thin commands for run-once and status to exercise daemon.
Acceptance: manual E2E via CLI for run-once; automated tests cover transport parity for persistent actions.

---

---
Update (T+10): Routing complete for RunOnce and persistent lifecycle. Next focus: ListSandboxes RPC.
Acceptance (expanded):
- ListSandboxes over UNIX socket returns stable, paginated list of sandbox summaries (id, phase, created_at, descriptor), with snapshot semantics (no partials).
- Error mapping includes versioning note; add protocol/version banner in initial handshake or as a Status field.
CLI:
- Add `sandboxctl list` consuming the RPC; default sort by created_at desc; support `--all` vs `--active` filters.
Anchors: src/api/socket.rs, src/bin/sandboxctl.rs, src/daemon/runtime.rs (registry exposure).

---

