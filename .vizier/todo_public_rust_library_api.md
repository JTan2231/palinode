Thread: S10 — Public Rust Library API (depends on SNAPSHOT time T, complements S6, unblocks S9)

Goal
Provide a first-class, programmatic Rust API for creating, running, and destroying sandboxes with the same behavior and guarantees as the daemon/API, enabling direct library use in agents and services.

Product-Level Acceptance Criteria
- Public crate exposes stable functions to: create, run_once, destroy, and query status/metrics.
- Inputs/outputs mirror the orchestration API: image/rootfs spec, resource limits, policy toggles, TTL/timeouts; returns exit status, stdout/err, and metrics.
- Cancellation semantics: callers can cancel a run and receive a reasoned result; library ensures teardown invariants are upheld.
- Examples/tests: runnable examples showing an end-to-end run_once; unit tests asserting parity with socket layer where applicable.
- Versioning: document stability expectations (semver) and deprecations policy.

Pointer-Level Anchors
- Crate surface: src/lib.rs exposes the public API and re-exports shared types.
- Examples: examples/run_once.rs demonstrating typical usage.

Trade Space (kept open)
- Whether the library talks to a local daemon or performs orchestration in-process is an internal choice; behavior must be identical from the caller’s perspective.
