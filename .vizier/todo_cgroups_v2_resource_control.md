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
