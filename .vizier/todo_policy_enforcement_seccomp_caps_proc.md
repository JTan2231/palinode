Thread: S4 — Policy Enforcement (depends on SNAPSHOT time T and S3)

Goal
Within the sandbox, strictly limit syscalls and capabilities and ensure /proc exposure is minimal.

Product-Level Acceptance Criteria
- A seccomp whitelist profile is applied early in PID 1 before exec of workload; disallowed syscalls terminate with EPERM/SECCOMP_RET_KILL as configured.
- All Linux capabilities dropped after mount setup; ambient capabilities cleared.
- /proc mounted with concealment; no /sys mounted; no devices aside from whitelisted null/zero/random/urandom.
- Attempting to mount or create device nodes inside sandbox fails.

Pointer-Level Anchors
- Module: src/policy.rs and code within sandbox_init.
- Configurable policy level via supervisor config, but MVP can hardcode a safe set.
Update (T+2): policy.rs present; no seccomp/caps configured; /proc policy absent.

Next Increments (Product-Level)
- Apply policy in PID 1 before exec:
  - Drop all capabilities, apply a basic seccomp whitelist, and mount /proc with restricted visibility; do not mount /sys. Acceptance: disallowed syscalls are blocked; capability checks fail inside sandbox.
- Config surface:
  - Respect PolicyHints in RunRequest (allow_network, privileged) to toggle policy. Acceptance: privileged=false is default and strict; privileged=true bypasses seccomp/caps for debugging only.

Anchors
- src/policy.rs (helpers)
- src/entry/sandbox_init.rs (application point)

---

