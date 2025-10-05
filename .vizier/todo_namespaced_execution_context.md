Thread: S3 — Namespaced Execution Context (depends on SNAPSHOT time T)

Goal
Launch the workload in isolated user, pid, mount, ipc, uts, and (by default) network-less namespaces, pivoting into the prepared rootfs with a proper PID 1 launcher.

Product-Level Acceptance Criteria
- Supervisor spawns a child with unshare(CLONE_NEWUSER|CLONE_NEWPID|CLONE_NEWNS|CLONE_NEWIPC|CLONE_NEWUTS|CLONE_NEWNET) and maps the calling user to root inside the namespace.
- Within the mount namespace, performs mount --make-rprivate /, pivot_root into the prepared rootfs, mounts a fresh /proc, and ensures /sys not mounted.
- PID 1 is a small launcher (sandbox_init) that sets up policy (see S4) and then execs the requested command.
- Default network: loopback down or absent; no outbound connectivity.

Pointer-Level Anchors
- Modules: src/ns.rs (namespace orchestration), src/entry/sandbox_init.rs (minimal PID 1 inside sandbox).
- Binary/entry for the in-sandbox init embedded or placed into the rootfs during prepare step.

Acceptance Notes
- ps from inside shows only sandbox processes; from host, processes are contained and labeled by cgroup.
Update (T+2): ns.rs and entry/sandbox_init.rs exist; no unshare/pivot_root executed; exec.rs is a stub.

Next Increments (Product-Level)
- Namespace setup and launch:
  - Unshare user/pid/mount/ipc/uts/net; map root inside; pivot_root to prepared root; mount /proc; launch sandbox_init as PID 1 which then execs workload. Acceptance: real exit code/stdout/err from the workload observed.
- Network default off:
  - Ensure no external network access; loopback down. Acceptance: outbound connections fail by default unless policy allows.

Anchors
- src/ns.rs (orchestration)
- src/entry/sandbox_init.rs (PID 1)
- src/daemon/exec.rs (invocation)

---


---
Note (T+7): Host-exec still in place; keep contract stable
- Maintain API/phase semantics so swapping to namespaces/rootfs later is transparent. Add TODO anchors in ns.rs and entry/sandbox_init.rs for planned unshare/pivot_root flow.


---

