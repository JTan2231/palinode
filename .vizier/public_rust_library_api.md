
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

