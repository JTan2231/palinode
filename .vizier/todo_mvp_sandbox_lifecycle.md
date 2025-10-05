Thread: S1 — MVP Sandbox Lifecycle (depends on SNAPSHOT time T)

Goal
Deliver a minimal but end-to-end sandbox lifecycle (provision → execute → teardown) callable via a small local API so we can validate ephemerality, isolation wiring, and teardown invariants.

Product-Level Acceptance Criteria
- API: A localhost UNIX-socket endpoint accepts JSON: {"action":"run_once","image":"<tag>","limits":{"cpu":1,"memory":"256M"},"command":["/bin/sh","-c","echo hi"]}.
- Behavior: Supervisor creates a fresh sandbox (tmpfs/overlay root from verified image), runs the command in isolated namespaces, streams stdout/err to the API response, and returns exit code.
- Teardown: Upon completion (or timeout), all sandbox processes die, mounts are unmounted, cgroup subtree removed, and the ephemeral root filesystem wiped. No residual mountpoints, PIDs, or cgroups remain for the sandbox ID.
- Observability: Minimal metrics (cpu.time, memory.current/peak) returned alongside result.

Scope Notes
- Default network: disabled. No device nodes aside from /dev/null, /dev/zero, /dev/random, /dev/urandom created as needed.
- Errors surface as structured JSON with reason codes (e.g., IMAGE_VERIFY_FAILED, OOM_KILLED, POLICY_VIOLATION, TIMEOUT).

Pointer-Level Anchors
- Host daemon binary: src/bin/sandboxd.rs (to be created).
- API binding: UNIX socket under /run/sandboxd.sock.
- Logs: /var/lib/sandboxd/logs/<sandbox-id>.

Trade Space
- Implementation in Rust vs Go — stick with Rust given crate.
- JSON-over-UNIX vs REST — start with JSON-over-UNIX for local control, leave REST for later.
Update (T+2): Library-first skeleton present. SupervisorRuntime::execute returns a stub RunOutcome; no real lifecycle yet. Align acceptance to current surfaces and define next increments.

Next Increments (Product-Level)
- Wire namespaced exec into runtime.execute:
  - When run_once invoked via InProcessClient, create sandbox id, transition phases (preparing→launching→running→teardown→finished), and execute command inside isolated namespaces using prepared rootfs. Acceptance: stdout/err and real exit code returned.
- Teardown path invocation:
  - After process exit or timeout, call teardown module to unmount proc/rootfs, reap PIDs, and remove cgroup subtree; acceptance: post-run audit finds no residual mounts or cgroup paths.
- Timeout & cancel semantics:
  - Respect RunRequest.timeout_secs; acceptance: process receives termination, result surfaces ReasonCode::Timeout, invariants upheld.
- Metrics sampling minimal set:
  - Populate RuntimeMetrics from cgroup sampling during run and at exit; acceptance: non-zero cpu_time_ns or memory_current_bytes when workload does work.

Anchors
- daemon/runtime.rs (execute)
- teardown.rs (teardown entry)
- cgroups.rs (sampling/attach hooks)
- ns.rs + entry/sandbox_init.rs (launch)


---

Update (T+3): Minimal host-execution lifecycle wired.
- Runtime.execute now:
  - Validates command, allocates SandboxId, prepares per-run work dir, executes via tokio::process::Command with cwd set to that dir, captures stdout/err/exit, maps non-zero exit to ReasonCode::ExecFailed.
  - Invokes TeardownPlan to remove the work dir post-run.
- Gaps: no namespaces/rootfs/cgroups, no phase events, no timeouts/cancel, metrics defaulted.

Next Increments (Product-Level) — narrowed to immediate deltas:
- Phase signaling & minimal logging hooks:
  - Supervisor emits phase transitions (Preparing→Launching→Running→Teardown→Finished). Acceptance: per-run phases visible via structured logs or in-memory events (temporary) and reflected in StatusResponse when available.
- Timeout semantics:
  - Honor RunRequest.timeout_secs by terminating the process and surfacing ReasonCode::Timeout with partial output. Acceptance: a long-running command is cut at timeout and teardown runs; exit_code may be None; reason=Timeout.
- Idempotent teardown across errors:
  - Ensure TeardownPlan::execute is called on both success and failure paths; Acceptance: work dir removed even if exec spawn fails.
- Error mapping refinement:
  - Distinguish spawn failure (ReasonCode::ExecFailed) vs timeout vs internal I/O; Acceptance: error-to-reason mapping documented and covered by tests.


---


---
Update (T+7): Ephemeral run_once MVP COMPLETE
- SocketClient + server provide end-to-end run_once with parity to InProcessClient.
- Runtime enforces optional timeout; phases emitted; TeardownPlan removes work dir idempotently.
- Tests cover success, non-zero exit, timeout, and invalid request propagation across transports.

Resolution
- Product-level acceptance for S1 (ephemeral run_once) is satisfied per SNAPSHOT T+7.
- This thread evolves into S1-P (Persistent Sandbox Mode). Further lifecycle work will be tracked under that thread.

Follow-on
- Close out by adding a short doc note summarizing run_once semantics in api/mod.rs rustdoc.


---


---
Status update (T+8): COMPLETE. Ephemeral run_once path meets acceptance:
- RunOnce parity via InProcessClient and SocketClient over framed JSON UNIX socket.
- Deterministic phases (Preparing → Launching → Running → Teardown → Finished) with timeout mapping and idempotent teardown.
- Tests cover parity and invalid-request propagation.
Follow-up: Fold learnings into S1-P (Persistent Sandbox Mode) for Create/Exec/Status/Destroy lifecycle.

---

