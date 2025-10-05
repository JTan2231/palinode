Thread: S6 — Orchestration Layer & API (depends on SNAPSHOT time T and S1-S5)

Goal
Expose a local control plane for create/run/destroy via a UNIX domain socket with JSON messages and stream stdout/err back to callers.

Product-Level Acceptance Criteria
- UNIX socket at /run/sandboxd.sock that accepts requests: create, run_once, destroy.
- run_once performs the full lifecycle and returns: {exit_code, stdout, stderr, metrics, reason?}.
- Support per-request timeouts and TTL; clean cancellation path kills sandbox and tears down state.
- Logs/metadata written to /var/lib/sandboxd/logs/<id>, including reasoned failures.

Pointer-Level Anchors
- Binary: src/bin/sandboxd.rs.
- Module: src/api.rs for request/response structs and socket server loop.

---
Update (library-first API alignment)

- Add requirement: Define a shared request/response model used by both the UNIX socket API and the in-crate Rust library surface to guarantee parity.
- Acceptance Criteria additions:
  - One canonical type set for create/run_once/destroy exposed publicly; socket messages are encoded forms of these types.
  - Programmatic calls (in-process) must exhibit identical semantics to socket-mediated calls, including timeouts/cancellation and returned artifacts.
- Anchor note:
  - Public types reside in lib crate (e.g., src/lib.rs or src/api/types.rs) and are consumed by both sandboxd and sandboxctl.


---

