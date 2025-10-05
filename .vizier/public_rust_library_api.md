
---
Update (T+6)

Progress
- InProcessClient::run_once implemented and exercised by runtime tests.
- SocketClient implemented for run_once with framing protocol; parity tests added.

Next Increments
- Fill out Create/Exec/Status/Destroy methods for persistent lifecycle.
- Provide examples and minimal docs for library consumers using both client types.
- Stabilize error types/messages surfaced to callers to match ReasonCode mapping.


---


---
T+8: Close parity gaps.
- Implement Create/Exec/Status/Destroy in InProcessClient and SocketClient.
- Add rustdoc with protocol/versioning notes and examples for both clients.
- Define stable error taxonomy (NotFound, Gone, Timeout, ExecFailed) already used over socket.
Acceptance: examples compile; doc tests for run_once and create/exec pass.

---

---
Update (T+9): Add ListSandboxes to public client trait.

Shape (product-level)
- fn list_sandboxes() -> Result<Vec<SandboxSummary>>
- SandboxSummary exposes: sandbox_id, phase, created_at, descriptor (optional), last_updated (optional).

Parity
- Both InProcessClient and SocketClient implement list_sandboxes with identical observable behavior and ordering.

Docs
- Examples show creating a sandbox then listing and destroying it.


---


---
T+10 update — Persistent lifecycle parity achieved

Completed:
- Client trait extended with exec_in_sandbox/status/destroy; both InProcess and Socket clients implement persistent actions.
- Examples: run_once example added; add persistent example next.

Next:
- Add list_sandboxes() returning Vec<SandboxSummary> with stable ordering; mirror over socket.
- Rustdoc: document ReasonCode changes (Gone/TtlExpired), log_path fields, and destroy semantics.
- Provide end-to-end examples: create → exec → status → destroy.


---

Note (T+10): Canonical plan lives in todo_public_rust_library_api.md. This file is a pointer.

---

