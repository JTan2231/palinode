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

---
Update (T+7): Promoted to Next Focus
- Ephemeral S1 complete; this thread (S1-P) is now the primary focus.
- Scope lock: sequential Exec only (no concurrent exec within a sandbox); Status + Destroy required; Create must return Ready with sandbox_id.

Immediate Next Increments (Product-Level)
1) API plumbing:
   - Extend api/socket.rs routing to accept Status and stub Create/Destroy (return NotImplemented where appropriate) to lay the path.
   - Add Client trait methods for create/status/destroy returning NotImplemented on SocketClient until server supports them.
   Acceptance: compiling clients with method stubs; Status over socket returns explicit not implemented.
2) InProcess registry (host-exec emulation):
   - Supervisor maintains in-memory registry keyed by SandboxId with phase and work dir; Exec attaches to cwd and runs command; Destroy cleans.
   Acceptance: create→exec→status→destroy round trip works in-process.
3) Parity plan:
   - Define acceptance tests that run the same flow via InProcess and (eventually) socket; for now, mark socket tests as ignored.
4) Concurrency rejection:
   - Exec while ExecRunning returns a clear error; Acceptance: error ReasonCode::Conflict or similar with message.
5) Timeout per Exec:
   - Same semantics as run_once; Acceptance: sandbox survives timeout, Status returns Ready after cleanup.


---

---
Update (T+10): Initial delivery complete across runtime, clients, socket, and CLI.
- Destroy semantics clarified: repeat destroy now yields Reason: Gone (no longer silently idempotent). Update acceptance to match.
- Status includes recent_executions and optional log_path.
- Next increments:
  1) TTL expiry: define sandbox-level TTL and surface TtlExpired consistently in Status/Exec/Destroy with tests.
  2) Cancellation: expose a cancel current exec API/command; status transitions must reflect cancellation reason distinctly from timeout.
  3) Inventory: integrate with ListSandboxes to make persistent contexts discoverable from outside their IDs (see S6/S10 threads).
  4) Error ergonomics: refine error taxonomy/messages for Conflict vs Gone vs NotFound.
Acceptance Criteria (amended)
- Destroy: first Destroy performs teardown; repeated Destroy returns Gone.
- Status: includes recent executions and log_path when available.

Anchors (confirm):
- src/daemon/runtime.rs (registry, phases, history)
- src/api/socket.rs (routing and error mapping)
- src/api/client.rs (trait + clients)
- src/logging.rs, src/metrics.rs (observability)
- src/bin/sandboxctl.rs (CLI parity)

---

