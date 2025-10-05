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

Update (T+3): TeardownPlan::execute now called from runtime and removes the sandbox work directory if present. It is idempotent for missing directories. Still no mount/process/cgroup handling or audit utilities.

Next Increments (Product-Level) — immediate focus:
- Broaden teardown surface:
  - Extend plan to handle mounts/processes/cgroups when they are introduced; for now, codify contract that work dir must be removed on any outcome. Acceptance: post-run, the work dir path does not exist; calling execute twice is a no-op.
- Failure-hardening:
  - If exec fails before creating work dir, teardown should not error; if partial files exist, they are removed. Acceptance: simulated early failures leave no residual directory.
- Add an audit helper (scaffold):
  - Provide a simple audit function that checks only for work dir absence now; later extended for mounts/cgroups. Acceptance: audit returns clean immediately post-run.


---


---
Update (T+7): Work dir removal guaranteed; broaden checks

Progress
- TeardownPlan::execute removes work dir idempotently on all paths; validated by tests.

Next Increments
- Add audit helper asserting work dir absence post-run; use in tests.
- Prepare extension points for mounts/cgroups/process trees; codify register/unregister contract in teardown.rs comments.


---


---
T+8 expansion:
- State: continue guaranteeing work dir removal; document idempotency.
- Future-proof: define invariants for mounts, cgroups, processes once added; add audit helper scaffold that lists residual resources for debugging.
Acceptance: tests confirm work dir is gone post-run and repeated teardown is a no-op.

---

---
Update (T+10): Teardown removes sandbox work directory; mounts/cgroups/process cleanup still pending.
Next:
- Define wipe invariants covering process tree termination, namespace unmounts, cgroup release, and file cleanup ordering.
- Acceptance: after Destroy (or TTL expiry), Status returns Gone; no leaked processes or mounts; repeated Destroy yields Gone consistently across transports.

---

