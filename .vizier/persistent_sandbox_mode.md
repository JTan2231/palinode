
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

