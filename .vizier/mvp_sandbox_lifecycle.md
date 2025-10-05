Update (T+4): Timeouts, phase logging, outcomes, and tests added on host exec path.
- Runtime.execute now emits phase transitions via tracing and enforces optional timeout derived from RunRequest.timeout_secs. Outcomes distinguish: success (reason=None), non-zero exit (reason=ExecFailed), spawn failure (reason=ExecFailed with stderr), and timeout (reason=Timeout; exit_code=None). Teardown errors are propagated; work dir removal verified by tests.

Immediate Next Increments (Product-Level):
- Cancellation API:
  - Expose a cancel handle/token on run_once to allow caller-initiated termination; Acceptance: invoking cancel transitions to Teardown, returns Timeout/Cancelled-equivalent reason, and invariants hold.
- Phase visibility to clients:
  - Surface phase transitions to consumers (event stream or status polling). Acceptance: client can observe the sequence without reading logs.
- Per-phase timings in metrics:
  - Populate RuntimeMetrics with durations for prepare/launch/run/teardown; Acceptance: response includes non-zero timings consistent with logs.
- Harden teardown on failures:
  - Guarantee teardown executes on all error branches (including internal I/O/join). Acceptance: tests assert no residual work dir on spawn error and on forced kill.
- Prepare integration of namespaced exec/rootfs:
  - Define contract so switching executor from host to namespace is transparent to clients; Acceptance: same API/phase semantics preserved when isolation lands.

Anchors: daemon/runtime.rs (execute), daemon/exec.rs (timeout/kill), teardown.rs (guarantees), metrics.rs (timings), api/mod.rs (phase events).

---


---
Update (T+5): Introduce Persistent Sandbox Mode
- Problem: Current lifecycle only supports run_once ephemeral execution with automatic teardown. We need a persistent sandbox that remains alive to run multiple commands until explicitly destroyed.
- Scope: Add a parallel lifecycle to ephemeral runs: Create → Ready → Exec (repeatable) → Destroy. Support a long-lived init process inside the sandbox that accepts commands.
- Acceptance Criteria (Product-level):
  1) API: New/extended requests allow creating a sandbox (Create), executing commands within it (ExecInSandbox), querying status (Status/Events), and destroying it (Destroy). Each operation returns clear outcomes and reasons on failure.
  2) Persistence: After Create succeeds, the sandbox persists across multiple exec calls without implicit teardown; work dir and allocated resources remain until Destroy.
  3) Isolation parity: Persistent mode uses the same or stronger isolation controls as ephemeral runs when those are available; in current host-exec mode, behavior is emulated with a controlled working directory and process scoping.
  4) Command semantics: Each exec provides argv, env, cwd (default sandbox root/work dir), optional timeout and cancellation token; returns exit_code, stdout, stderr, and timing metrics. Timeouts affect the command only, not the sandbox survival.
  5) Concurrency: Reject concurrent execs on the same sandbox with a clear error; queueing is out of scope for MVP.
  6) Teardown: Destroy guarantees termination of any in-sandbox processes, release of resources, and removal of sandbox directories; idempotent.
  7) Observability: Status exposes sandbox phase (Creating, Ready, ExecRunning, ExecTimedOut, Destroying, Destroyed) and last N command results in memory; tracing includes sandbox_id and command_id.
  8) CLI/Daemon parity: Library InProcessClient and socket client both support the persistent lifecycle; CLI offers `sandboxctl create`, `exec`, `status`, `destroy` happy path.
- Notes:
  - Keep implementation open: a resident process vs per-exec spawn is a trade space; acceptance focuses on observable behavior and lifecycle guarantees.


---


---
Update (T+6)

Progress
- Ephemeral run_once path complete with timeouts, phase logging, teardown guarantees, and socket+library parity.

Next Increments
- Shift focus to S1-P: deliver persistent sandbox mode with sequential Exec and Status/Destroy semantics.
- Add cancellation API for in-flight run_once/exec (optional for MVP but desirable) and per-phase timings in Metrics.


---


---
Status update (T+8): COMPLETE. Ephemeral run_once path meets acceptance:
- RunOnce parity via InProcessClient and SocketClient over framed JSON UNIX socket.
- Deterministic phases (Preparing → Launching → Running → Teardown → Finished) with timeout mapping and idempotent teardown.
- Tests cover parity and invalid-request propagation.
Follow-up: Fold learnings into S1-P (Persistent Sandbox Mode) for Create/Exec/Status/Destroy lifecycle.

---

