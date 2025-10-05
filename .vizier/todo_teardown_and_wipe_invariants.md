Thread: S8 — Teardown & Wipe Invariants (depends on SNAPSHOT time T and S1-S6)

Goal
Guarantee idempotent teardown that leaves no residual mounts, processes, or cgroups; ensure no persistent state beyond logs/metadata.

Product-Level Acceptance Criteria
- Teardown sequence kills remaining processes in the sandbox's PID namespace, drains and unmounts all mounts including proc and tmpfs, detaches and deletes cgroup subtree, and securely wipes any tmpfs/overlay artifacts.
- Re-running teardown on an already cleaned sandbox is a no-op without error.
- Post-teardown audit command returns clean: no mounts under the sandbox mount prefix, no processes in cgroup, cgroup path absent.

Pointer-Level Anchors
- Module: src/teardown.rs invoked by supervisor on normal exit and timeout/cancel paths.
Update (T+2): teardown.rs exists but unused; no audit utilities.

Next Increments (Product-Level)
- Teardown orchestration:
  - Provide a single entry that kills remaining PIDs, unmounts mounts, detaches namespaces if needed, and deletes cgroups and temp dirs. Acceptance: safe to call multiple times; returns Ok if already clean.
- Post-run audit:
  - Implement an audit check that validates no mounts/cgroups/processes remain for sandbox id. Acceptance: audit returns clean immediately post-run.

Anchors
- src/teardown.rs (API)
- daemon/runtime.rs (call sites)

---

