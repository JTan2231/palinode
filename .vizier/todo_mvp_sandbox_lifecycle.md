Thread: S1 — MVP Sandbox Lifecycle (depends on SNAPSHOT time T)

Goal
Deliver a minimal but end-to-end sandbox lifecycle (provision → execute → teardown) callable via a small local API so we can validate ephemerality, isolation wiring, and teardown invariants.

Product-Level Acceptance Criteria
- API: A localhost UNIX-socket endpoint accepts JSON: {"action":"run_once","image":"<tag>","limits":{"cpu":1,"memory":"256M"},"command":["/bin/sh","-c","echo hi"]}.
- Behavior: Supervisor creates a fresh sandbox (tmpfs/overlay root from verified image), runs the command in isolated namespaces, streams stdout/err to the API response, and returns exit code.
- Teardown: Upon completion (or timeout), all sandbox processes die, mounts are unmounted, cgroup subtree removed, and the ephemeral root filesystem wiped. No residual mountpoints, PIDs, or cgroups remain for the sandbox ID.
- Observability: Minimal metrics (cpu.time, memory.current/peak) returned alongside result.

Scope Notes
- Default network: disabled. No device nodes aside from /dev/null, /dev/zero, /dev/random, /dev/urandom created as needed.
- Errors surface as structured JSON with reason codes (e.g., IMAGE_VERIFY_FAILED, OOM_KILLED, POLICY_VIOLATION, TIMEOUT).

Pointer-Level Anchors
- Host daemon binary: src/bin/sandboxd.rs (to be created).
- API binding: UNIX socket under /run/sandboxd.sock.
- Logs: /var/lib/sandboxd/logs/<sandbox-id>.

Trade Space
- Implementation in Rust vs Go — stick with Rust given crate.
- JSON-over-UNIX vs REST — start with JSON-over-UNIX for local control, leave REST for later.
