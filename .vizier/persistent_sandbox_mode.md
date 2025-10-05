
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


---
T+10 update — Initial delivery COMPLETE

Delivered:
- Runtime registry with Create → Exec (sequential) → Status (with history) → Destroy.
- Error semantics: repeat Destroy returns Gone (no longer silently idempotent).
- Socket server routes Create/Exec/Destroy/Status; clients (InProcess/Socket) implemented.
- CLI wired: sandboxctl create/exec/status/destroy.

Acceptance now satisfied for: Create readiness, sequential Exec, Status history, Destroy behavior.

Remaining scope:
- TTL: enforce and surface TtlExpired consistently across runtime/socket/clients; add tests and CLI messaging.
- Cancellation API: expose cancel for in-flight Exec with clear outcome (Cancelled) and logs.
- Registry integration with inventory: power upcoming ListSandboxes with stable ordering and snapshot semantics.
- Ergonomics: improve error messages for NotFound/ConcurrentExec/Destroyed in CLI output and rustdoc examples.


---

Note (T+10): This document mirrors S1-P canonical plan. Delivery complete for Create/Exec/Status/Destroy with updated Destroy semantics (repeat returns Gone). Remaining: TTL expiry, cancellation API, inventory listing. See todo_persistent_sandbox_mode.md for authoritative checklist.

---

