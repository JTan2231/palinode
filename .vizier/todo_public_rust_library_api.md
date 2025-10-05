Thread: S10 — Public Rust Library API (depends on SNAPSHOT time T, complements S6, unblocks S9)

Goal
Provide a first-class, programmatic Rust API for creating, running, and destroying sandboxes with the same behavior and guarantees as the daemon/API, enabling direct library use in agents and services.

Product-Level Acceptance Criteria
- Public crate exposes stable functions to: create, run_once, destroy, and query status/metrics.
- Inputs/outputs mirror the orchestration API: image/rootfs spec, resource limits, policy toggles, TTL/timeouts; returns exit status, stdout/err, and metrics.
- Cancellation semantics: callers can cancel a run and receive a reasoned result; library ensures teardown invariants are upheld.
- Examples/tests: runnable examples showing an end-to-end run_once; unit tests asserting parity with socket layer where applicable.
- Versioning: document stability expectations (semver) and deprecations policy.

Pointer-Level Anchors
- Crate surface: src/lib.rs exposes the public API and re-exports shared types.
- Examples: examples/run_once.rs demonstrating typical usage.

Trade Space (kept open)
- Whether the library talks to a local daemon or performs orchestration in-process is an internal choice; behavior must be identical from the caller’s perspective.
Update (T+2): lib.rs re-exports types and clients; InProcessClient::run_once delegates to supervisor stub. create/destroy/status are unimplemented.

Next Increments (Product-Level)
- Stabilize Client trait semantics:
  - Define behavior for timeouts, cancellations, and error mapping to ReasonCode. Acceptance: documented rustdoc and unit tests assert mapping.
- Implement create/destroy/status in InProcessClient:
  - Acceptance: round-trip create returns StatusResponse with Preparing/Running phases; destroy tears down and returns Ack.
- Examples:
  - Add examples/run_once.rs demonstrating typical usage; Acceptance: cargo run --example run_once executes and prints outcome.
- Docs:
  - Add README and module-level docs explaining library-first usage and parity with socket client.


---


---
Update (T+7): RunOnce parity achieved; expand surface gradually

Progress
- Client trait exposes run_once; InProcessClient and SocketClient implement it with matching semantics and ReasonCode mapping.

Next Increments (Product-Level)
- Add create/status/destroy methods to Client with default NotImplemented errors on SocketClient until server routes exist.
- Provide examples/run_once.rs demonstrating both clients; ensure cargo example runs.
- Rustdoc: document timeout and error mapping; include minimal migration guidance as API grows.
- Tests: unit test for error parity across clients; begin stubbing persistent lifecycle tests (ignored until server support).


---


---
T+8: Close parity gaps.
- Implement Create/Exec/Status/Destroy in InProcessClient and SocketClient.
- Add rustdoc with protocol/versioning notes and examples for both clients.
- Define stable error taxonomy (NotFound, Gone, Timeout, ExecFailed) already used over socket.
Acceptance: examples compile; doc tests for run_once and create/exec pass.

---

---
Update (T+10): Library trait and clients support run_once and persistent lifecycle. Next: list_sandboxes() with parity across InProcessClient and SocketClient. Add rustdoc examples, stabilize error taxonomy (Gone vs NotFound vs Conflict vs TtlExpired), and ensure log_path/recent_executions are documented.
Acceptance:
- New method list_sandboxes() returns summaries with ordering guarantee.
- Rustdoc examples compile (doctests) for run_once, create/exec/status/destroy, and list.
- Error enum variants and ReasonCode documented with mapping table.

---

