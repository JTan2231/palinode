
---
Refine scope (T+8): Prioritize end-to-end Create/Exec/Status/Destroy with API/transport parity.
Acceptance:
- Create returns sandbox_id and phase Ready; allocates persistent work dir.
- Exec runs in the same sandbox context; sequential execution semantics; timeout support per Exec; stdout/stderr captured.
- Status returns current phase and last outcome if finished; returns NotFound for unknown ids.
- Destroy idempotently tears down sandbox and releases resources; returns Gone for repeated calls.
- Parity: InProcessClient and SocketClient implement all four; socket server routes all four.
- Tests: client parity, sequential Exec ordering, idempotent Destroy, Status transitions.
Out of scope (for now): namespaces/cgroups; rootfs templates.
Notes: Reuse existing phase model; extend SupervisorRuntime with registry; extend API enums as needed without breaking RunOnce.

---

---
Update (T+9): Add "List active sandboxes" as a first-class capability tied to the persistent lifecycle.

Context (links):
- Thread S1-P — Persistent Sandbox Mode
- Depends on S6 — Orchestration Layer & API parity and S9/S10 — CLI + Library parity

Problem
- Users need a straightforward way to observe current sandboxes to pair with Exec/Destroy flows. No registry or list surface exists.

Proposed Behavior (Product level)
- Library surface exposes a ListSandboxes operation that returns an ordered collection of sandbox summaries for all sandboxes known to the supervisor that are not yet destroyed.
- Summaries include minimally: sandbox_id, phase/status (Ready/Running/Teardown/Finished/Error), age or created_at timestamp, and a short descriptor (e.g., last/initial command or label) when available.
- CLI adds `sandboxctl list` that mirrors the library: prints a concise table by default. Optional flags (e.g., `--all` to include finished-but-not-destroyed, `--quiet` for ids only) are allowed but not required for MVP.

Acceptance Criteria
- After Create, `list` shows the new sandbox as Ready with a recent age/created_at.
- After Exec transitions, `list` reflects Running/Finished appropriately while the sandbox remains in the registry.
- After Destroy, the sandbox no longer appears in the default `list` output.
- InProcess and Socket clients return the same set and ordering for ListSandboxes under identical state.
- Concurrent List calls do not block Exec/Destroy and reflect a snapshot view without partial/duplicated entries.

Notes/Constraints
- Keep implementation open: registry representation/retention policy is not mandated here. MVP can retain finished sandboxes until Destroy.
- Integrate with Status semantics so that phases shown by List are consistent with Status for any single id.

Test Plan (high level)
- Integration test: create two sandboxes; verify `list` shows both as Ready; exec one; verify phases reflect; destroy both; verify `list` empty.
- Socket parity test: perform the same flow via SocketClient and InProcessClient and compare responses.


---

