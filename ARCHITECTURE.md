# Palinode Sandbox Architecture Plan

## Mission & Scope
- Deliver a Rust-first sandboxing stack that provides ephemeral, isolated execution on a single host.
- Align implementation with threads S1–S10 in `.vizier/`, treating them as the authoritative acceptance criteria.
- Support both a daemon-driven UX (`sandboxd` over a UNIX socket) and an in-process Rust library with identical semantics.

## High-Level Topology
```
+----------------------+           +----------------------------+
|  palinode (lib crate)|<--------->| sandboxd (daemon binary)  |
|  - API types         |           | - UNIX socket server       |
|  - Run orchestration |           | - Sandbox supervisor       |
+----------^-----------+           +-----------^----------------+
           |                                   |
           | in-process                        | per-request spawn
           | calls                             | and teardown
+----------+-----------+           +-----------+----------------+
| sandboxctl (CLI)     |           | Host Facilities            |
| - Thin wrapper over  |           | - /var/lib/sandbox-images  |
|   palinode::client   |           | - /sys/fs/cgroup/sandboxes |
+----------------------+           | - tmpfs/overlay mounts     |
                                   | - /run/sandboxd.sock       |
                                   +----------------------------+
```

## Lifecycle Overview (run_once)
1. **Request ingress**: JSON payload accepted via UNIX socket or direct library call and decoded into canonical request types.
2. **Validation**: Limits, image references, TTL, and policy hints are checked; host capabilities (cgroup v2, user namespaces) are verified.
3. **RootFS preparation (S2)**: `prepare_rootfs` verifies image hash, materialises an ephemeral root, and stages `sandbox_init` plus policy files.
4. **Cgroup setup (S5)**: Per-sandbox controllers configured under `/sys/fs/cgroup/sandboxes/<id>` with limits and telemetry hooks.
5. **Namespace fork (S3)**: Supervisor unshares required namespaces, remaps UID/GID, pivots into rootfs, mounts `/proc`, leaves `/sys` absent.
6. **Policy enforcement (S4)**: In-sandbox PID 1 (`sandbox_init`) applies seccomp profile, drops capabilities, and locks down `/proc`.
7. **Workload execution**: `sandbox_init` execs the requested command; stdout/stderr are streamed by the supervisor to the caller.
8. **Monitoring (S5/S7)**: Resource metrics sampled mid-flight; OOM/pids events surface through structured errors and logs.
9. **Teardown (S1/S8)**: On normal exit, timeout, or cancellation the supervisor kills residual processes, unmounts, detaches cgroups, wipes ephemeral state.
10. **Response**: Caller receives `{exit_code, stdout, stderr, metrics, reason}`; logs land in `/var/lib/sandboxd/logs/<sandbox-id>`; optional metrics file exported.

### Persistent Lifecycle (`create`, `destroy`)
- `create` provisions a sandbox ID with a prepared rootfs, live cgroup directory, and policy snapshot but defers workload exec; TTL countdown starts after provisioning and is enforced by the supervisor watchdog.
- While created, callers can run multiple commands via future `exec` variants or reuse the namespace depending on policy; for this iteration we scope to preparing resources and waiting for a single deferred `run_once` within the TTL window.
- `destroy` (or TTL expiry) invokes the same teardown planner as step 9, emitting `ReasonCode::TtlExpired` if the sandbox aged out without explicit destroy.
- Both daemon and library expose `SandboxStatus { phase, age, ttl_remaining, last_exit, metrics }` so schedulers can poll for cleanup before TTL hits zero.

## Module & Crate Layout
```
src/
├── lib.rs                // public Rust API surface (S10)
├── api/
│   ├── mod.rs            // shared request/response types (S6/S10)
│   ├── socket.rs         // UNIX socket server bindings
│   └── client.rs         // in-process client + CLI adapter (S9)
├── daemon/
│   ├── supervisor.rs     // high-level lifecycle orchestration (S1)
│   ├── runtime.rs        // run_once state machine, cancellation wiring
│   ├── exec.rs           // process spawning, IO piping
│   └── config.rs         // daemon configuration & capability checks
├── rootfs.rs             // image verification & ephemeral root prep (S2)
├── cgroups.rs            // cgroup v2 interactions, sampling (S5)
├── ns.rs                 // namespace creation & user mapping (S3)
├── policy.rs             // seccomp, capabilities, /proc shaping (S4)
├── entry/
│   └── sandbox_init.rs   // PID 1 inside sandbox (S3/S4)
├── teardown.rs           // teardown sequencing & idempotence (S8)
├── metrics.rs            // metric structs, Prometheus export (S7)
├── logging.rs            // structured logging pipeline (S7)
└── util/
    ├── fs.rs             // filesystem helpers, secure deletion
    └── result.rs         // error types & reason codes

src/bin/
├── sandboxd.rs           // daemon entrypoint (S1/S6)
└── sandboxctl.rs         // CLI wrapper delegating to lib (S9)

examples/
└── run_once.rs           // public API example (S10)
```

## Core Components

### Canonical API Surface (S6, S9, S10)
- `RunOnceRequest { sandbox_id, image: ImageSpec, limits: ResourceLimits, command: CommandSpec, timeout: Duration, ttl: Duration, policy: PolicyRef }`.
- `RunOnceResponse { exit_code, stdout: Vec<u8>, stderr: Vec<u8>, metrics: RuntimeMetrics, reason: Option<ReasonCode> }`.
- `CreateRequest { sandbox_id, image: ImageSpec, limits: ResourceLimits, ttl: Duration, policy: PolicyRef }` provisions ahead of execution; `DestroyRequest { sandbox_id, reason: DestroyReason }` triggers teardown with caller intent captured for logging.
- `DestroyReason::{UserInitiated, TtlExpired, Reconcile}` clarifies operator intent and feeds observability dashboards.
- `SandboxStatus { sandbox_id, phase, ttl_remaining, last_exit: Option<RunOnceResponse>, metrics: Option<RuntimeMetrics> }` backs the `status` verb and mirrors supervisor tracking.
- Library API returns `Result<RunOnceResponse, SupervisorError>`; CLI prints JSON, while `create`/`destroy`/`status` surface `Result<(), SupervisorError>` or `Result<SandboxStatus, SupervisorError>` as appropriate.
- Cancellation tokens propagated through both the socket session and in-process API; reasons captured in `ReasonCode::{Timeout, Cancelled, TtlExpired, OomKilled, PolicyViolation, ImageVerifyFailed, IoError, Internal}` with `Cancelled` reserved for explicit caller aborts.

### Cancellation Semantics
- Every request carries an optional cancellation handle; library callers obtain it from `Client::run_once` and may trigger it, while socket clients rely on control messages or connection close (treated as cancel-on-drop).
- Timeout, TTL expiry, and explicit cancellation all engage the supervisor stop path but emit distinct reason codes: `Timeout` for run duration breaches, `TtlExpired` for watchdog expiry between create and run, and `Cancelled` for user-initiated aborts.
- Supervisor escalates signals in order: SIGTERM into the sandbox PID namespace, short grace period (configurable), then SIGKILL; teardown proceeds once processes exit or are forced out of the cgroup.
- Cancellation outcome is reflected in logs (`phase=teardown reason=cancelled`) and the response payload so schedulers can differentiate retries from policy failures.

### RootFS Preparation (S2)
- `prepare_rootfs(tag, sandbox_id)` steps:
  1. Locate `/var/lib/sandbox-images/<tag>.tar.gz` and `<tag>.sha256`; validate digest.
  2. Materialise working directory under `/var/lib/sandboxd/work/<sandbox_id>/root` on tmpfs.
  3. Extract tarball using `libarchive`/`tar` crate with filtering to drop device nodes and setuid bits.
  4. Apply optional overlays from `/opt/sandbox/overlays/<tag>/` onto the tmpfs root.
  5. Stage `sandbox_init` binary and policy config into `/sbin/` inside the rootfs.
  6. Seal root: remove write perms where allowed, set extended attributes to prevent mutation when possible.
- `PreparedRoot` struct retains mount points, cleanup handles, and the path to pivot into.

### Namespace & Execution (S3)
- `NamespaceBuilder` orchestrates `clone3` or `unshare` with flags `CLONE_NEWUSER | CLONE_NEWPID | CLONE_NEWNS | CLONE_NEWIPC | CLONE_NEWUTS | CLONE_NEWNET`.
- UID/GID mapping: map caller UID/GID (likely root) to namespace root; optionally allow subordinate mappings.
- Mount flow:
  - `mount --make-rprivate /` to detach propagation.
  - Bind mount prepared root to a new mount point.
  - Use `pivot_root` to move into the sandbox root; umount old root.
  - Mount fresh `/proc`; do not mount `/sys`.
- Network namespace left with loopback down; no other interfaces configured.
- PID 1: `sandbox_init` performs policy setup then `execve` workload.

### Policy Enforcement (S4)
- `sandbox_init` sequence:
  1. Drop ambient capabilities via `prctl`.
  2. Apply seccomp profile generated from `policy.rs`; default whitelist for basic utilities (`read`, `write`, `exit`, `futex`, etc.).
  3. Mount `/proc` with hidepid=2 and nodev; ensure `/dev/null`, `/dev/zero`, `/dev/random`, `/dev/urandom` exist via bind-mounts from a prepared `/dev` tree.
  4. Block mount and mknod attempts by leaving relevant capabilities absent and using seccomp.
- Policy tuning stored in `policy::PolicyProfile` allowing future variants (e.g., enabling networking).

### Resource Control & Metrics (S5, S7)
- `CgroupManager`:
  - Creates `/sys/fs/cgroup/sandboxes/<sandbox-id>` directory.
  - Writes `memory.max`, `cpu.max`, `pids.max` from request limits.
  - Attaches `sandbox_init` PID to cgroup and tracks handle for descendant membership.
  - Subscribes to OOM and `pids.events` via eventfd and integrates signals into supervisor.
- Sampling: gather `memory.current`, `memory.peak`, `cpu.stat`, throttling counters at start, periodic tick, and completion.
- Metrics export: `RuntimeMetrics { cpu_time, cpu_throttled_ns, mem_current, mem_peak, read_bytes, write_bytes }` stored in response and optionally appended to `/var/lib/sandboxd/metrics.prom`.

### Supervisor Runtime (S1, S6)
- `SandboxSupervisor` (daemon side) implements state machine with phases: `Preparing -> Launching -> Running -> Teardown -> Finished`.
- Each run executed inside a `tokio::task::JoinSet` to allow concurrent sandboxes with cancellation tokens.
- IO streaming handled via pipes; stdout/stderr forwarded to caller and appended to log files.
- Logs: JSON lines with schema `{timestamp, sandbox_id, phase, message, metrics?, reason?}` written through `logging::StructuredLogger` to `/var/lib/sandboxd/logs/<id>/events.log`.
- Cancellation/timeout: `tokio::time::timeout` guard; on expiry, supervisor sends SIGTERM/SIGKILL inside PID namespace and triggers teardown.

### Teardown & Wipe (S8)
- `TeardownPlan` enumerates cleanup steps with idempotent checks:
  1. Signal remaining processes via cgroup `kill` interface or namespace PID 1.
  2. Wait with bounded timeout; escalate to SIGKILL if necessary.
  3. Unmount `/proc`, bind mounts, tmpfs; ensure mount namespace dissolves on process death.
  4. Remove cgroup directory, retrying while processes linger.
  5. Securely delete tmpfs workspace; if using overlay, drop upper/work directories.
- Post-teardown audit function ensures no mounts remain beneath `/var/lib/sandboxd/work/<id>` and cgroup path absent.

### Observability (S7)
- Structured logging via `tracing` with JSON formatter; tags include sandbox ID, phase, and reason codes.
- Log retention defaults to 72 hours of per-sandbox logs under `/var/lib/sandboxd/logs/<id>/` with size-based rotation; configurable sinks (stdout, journald) are pluggable later.
- Metrics sampling occurs on lifecycle milestones (start, steady-state tick every 500 ms, teardown) and when cgroup events fire; supervisors coalesce samples before emitting responses to bound payload size.
- Metrics emitter writes Prometheus exposition format by default to `/var/lib/sandboxd/metrics.prom`; optional `/metrics` HTTP endpoint is off by default and enabled via config toggle requiring file-mode 600 credentials to mitigate accidental exposure.
- Response payload always includes the latest metrics snapshot and exit disposition; long-lived sandboxes can query `status` for the most recent sample without triggering execution.

### CLI & SDK (S9)
- `sandboxctl` uses `palinode::client::SocketClient` to issue JSON requests, stream stdout/stderr to terminal in real time, and print summary metrics.
- CLI commands: `run`, `create`, `destroy`, `status`; flags map 1:1 to library builder methods (e.g., `--cpu 1 --mem 512M --ttl 5m` mirrors `ResourceLimits::with_cpu(1).with_memory("512M"); RequestBuilder::ttl(Duration::from_minutes(5))`).
- `status` prints `SandboxStatus` including TTL remaining and last known exit info; exits non-zero if the sandbox is missing or expired, mirroring library error semantics.
- Library provides `Client::run_once(params)` that transparently decides between direct invocation and socket communication based on config; create/destroy/status reuse the same canonical types and enforce parity through shared code paths.
- CI integration example (`examples/run_once.rs` and docs) demonstrates using the library to run `cargo test` inside a sandbox, collect metrics, and react to `ReasonCode` values; CLI example scripts mirror the same workflow.

### Entry Binary (`sandbox_init`)
- Built as part of the crate with `#[no_std]` avoided; small `std` binary compiled and staged into rootfs.
- Responsibilities: set up `/dev`, apply policy, drop privileges, exec workload; on failure, exit with distinct codes for policy vs exec errors.

## Configuration & Host Preconditions
- Startup performs capability checks: ensure `/sys/fs/cgroup/cgroup.controllers` contains required controllers, `/proc/self/ns/user` indicates user namespace support, and overlay/tmpfs mount permissions available.
- Configuration file (e.g., `/etc/sandboxd/config.toml`) optionally overrides image store paths, default limits, log directory, metrics mode.
- Daemon pid file at `/run/sandboxd.pid` to avoid duplicates.

## Error Handling & Reason Codes
- `SupervisorError` taxonomy aligns with acceptance criteria: `ImageVerifyFailed`, `RootfsPrepareFailed`, `NamespaceSetupFailed`, `PolicyEnforcementFailed`, `ExecFailed`, `Timeout`, `Cancelled`, `TtlExpired`, `OomKilled`, `PidsLimitExceeded`, `IoError`, `Internal`.
- Errors propagate to responses and logs with context (stderr snippet, errno, syscall).

## Testing & Validation Strategy
- Unit tests for: hash verification, policy profile generation (including seccomp syscall allowlist), cgroup configuration writing (guarded behind feature flag with temp dirs), namespace planning (mocked wrappers).
- Integration tests (behind `#[cfg(test)]` or separate crate) launching lightweight BusyBox commands with network disabled and asserting stdout parity and resource metrics capture.
- Teardown tests ensuring idempotence by running teardown twice and running post-audit commands that confirm mounts/cgroups are gone.
- API parity tests invoke the same scenario via library and socket paths to verify identical responses and reason codes; cancellation tests cover timeout, explicit cancel, and TTL expiry cases.
- Example `examples/run_once.rs` compiled in CI to ensure API usability alongside a scripted `sandboxctl` run to guard CLI/library parity.

## Delivery Phases (thread alignment)
1. **S1 MVP Lifecycle**: bootstrap `sandboxd` with run_once flow using in-memory stubs for cgroups/policy; verify teardown skeleton.
2. **S2 RootFS**: implement hash-verified rootfs prep and overlay hooks; integrate into lifecycle.
3. **S3 Namespaces**: add namespace orchestration and embed `sandbox_init`.
4. **S4 Policy**: enforce seccomp/capability drops with hardened `/proc`.
5. **S5 Resource Control**: wire cgroup v2 limits and sampling.
6. **S6 Orchestration API**: finalize UNIX socket protocol, shared types, cancellation semantics.
7. **S7 Observability**: structured logging and metrics export path.
8. **S8 Teardown**: harden cleanup, idempotence checks, audit tooling.
9. **S9 SDK & CLI**: expose client wrappers, CLI delegating to the library.
10. **S10 Public Rust API**: polish library surface, docs, examples, semver commitments.

## Risks & Mitigations
- **Host feature detection**: guard startup with explicit checks and actionable errors to avoid undefined behavior on unsupported kernels.
- **Seccomp coverage**: begin with conservative whitelist; include audit mode flag for early debugging.
- **Cgroup cleanup race**: implement retries with exponential backoff and logging for lingering processes.
- **Large stdout/stderr handling**: stream via bounded ring buffer to avoid memory blow-up while allowing optional file persistence.
- **Image verification bottlenecks**: cache verified digests and reuse base layers if we later adopt overlayfs.

## Open Questions (to resolve early)
- Decide between `clone3` vs `unshare + fork` based on kernel support requirements.
- Determine default BusyBox image provisioning mechanism during development.
- Clarify whether library should auto-start daemon or rely on external management.
