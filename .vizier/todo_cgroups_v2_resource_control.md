Thread: S5 — Resource Control (depends on SNAPSHOT time T)

Goal
Create and manage a per-sandbox cgroup v2 subtree enforcing CPU, memory, pids, and IO limits; expose minimal metrics and events to the orchestrator.

Product-Level Acceptance Criteria
- For each sandbox id, a cgroup directory under /sys/fs/cgroup/sandboxes/<id> is created with configured memory.max, cpu.max/quota, and pids.max.
- The sandbox init process is attached to this cgroup; descendants inherit membership.
- OOM events and pids.max violations surface as structured errors in the supervisor API and logs; memory.current/peak, cpu.stat sampled during execution and returned at end.
- On teardown, the subtree is removed; if processes remain, they are signaled/terminated until the cgroup is empty.

Pointer-Level Anchors
- Module: src/cgroups.rs handling creation, attachment, sampling, and teardown.

Notes
- Requires cgroup v2 unified hierarchy; detect and refuse to run otherwise with clear error.
Update (T+2): cgroups.rs module exists but unused; RuntimeMetrics is present in outcomes but not populated from kernel.

Next Increments (Product-Level)
- Enforce limits on run_once path:
  - When executing, create per-sandbox cgroup v2 subtree and apply memory/cpu/pids limits from ResourceLimits. Acceptance: exceeding memory triggers OOM-kill surfaced as ReasonCode::OomKilled; pids limit yields PidsLimitExceeded.
- Sampling for metrics:
  - Sample memory.current/peak and cpu.stat during run and on exit; populate RuntimeMetrics. Acceptance: metrics reflect workload activity and are included in RunOutcome.
- Teardown removal:
  - On exit/teardown, ensure cgroup subtree is empty and removed. Acceptance: cgroup path no longer exists.

Anchors
- src/cgroups.rs (create/attach/sampling/teardown)
- daemon/runtime.rs (integration points)

---

