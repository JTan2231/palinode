Update (T+4): Teardown invoked on all execution paths; errors propagated; tests assert work dir removal.

Immediate Next Increments (Product-Level):
- Always-on teardown in error branches:
  - Ensure TeardownPlan::execute is invoked even when Executor returns early errors (spawn, I/O, timeout). Acceptance: tests for spawn failure and timeout confirm no work dir remains.
- Audit helper (work dir scope):
  - Add audit_work_dir_clean(sandbox_id) that verifies absence of work dir and returns a structured report. Acceptance: used in runtime tests to assert cleanliness post-run.
- Logging and diagnostics:
  - Emit a single structured log at Teardown start/end with counts of removed files/dirs; Acceptance: visible in tracing output and useful for debugging.
- Contract note for future surfaces:
  - Document that mounts, processes, and cgroups must register with TeardownPlan when those subsystems land; Acceptance: code comments and TODO anchors in teardown.rs.

---


---
Update (T+6)

Progress
- TeardownPlan removes per-run work dir; idempotent.
- Socket server ensures socket file is removed on shutdown.

Next Increments
- Broaden invariants to include mounts, cgroups, and process tree termination for persistent sandboxes.
- Add audit helper to verify no residue under state_dir and no leaked fds.


---


---
T+8 expansion:
- State: continue guaranteeing work dir removal; document idempotency.
- Future-proof: define invariants for mounts, cgroups, processes once added; add audit helper scaffold that lists residual resources for debugging.
Acceptance: tests confirm work dir is gone post-run and repeated teardown is a no-op.

---


---
T+10 update — Clarify destroy semantics

Notes:
- Destroy now returns an error (Gone) on repeat rather than silently succeeding; update invariants to reflect user-visible behavior vs internal idempotency.
- Work directory removal remains guaranteed on first destroy; no mounts/cgroups/process cleanup yet.

Next:
- Define observable guarantees for partial teardown failures once isolation subsystems arrive (e.g., cgroup/mount leaks) and how Status/List will report them.


---

