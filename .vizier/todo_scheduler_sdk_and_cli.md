Thread: S9 — Scheduler/SDK Integration (depends on SNAPSHOT time T and S6)

Goal
Provide a thin client and CLI to drive sandboxd from agent frameworks and CI.

Product-Level Acceptance Criteria
- CLI: sandboxctl run --image base-minimal --cpu 1 --mem 512M -- /usr/bin/python3 /agent/task.py communicates via /run/sandboxd.sock.
- SDK: minimal library in Rust (and later Python) offering create/run/destroy wrappers with typed responses.
- Example integration script for CI that runs unit tests inside sandboxes.

Pointer-Level Anchors
- Binaries: src/bin/sandboxctl.rs (CLI); lib crate exposing client API under src/client.rs.

---
Update (programmatic-first directive)

- Reframe priority: The Rust library is the primary integration surface; the CLI is a thin wrapper over the library API.
- Acceptance Criteria additions:
  - CLI subcommands delegate exclusively to the library without bespoke logic.
  - Provide code examples: using the library to run a command and collect outputs/metrics; parity with CLI flags.
  - Publish minimal crate docs (README + rustdoc examples) demonstrating programmatic use.
- Scope note:
  - Python bindings remain a follow-on after Rust library API is stable; keep interface stable enough for FFI or SDK generation.


---

Update (T+2): Client trait and SocketClient/InProcessClient exist; socket transport not implemented; CLI binary present but not wired.

Next Increments (Product-Level)
- CLI uses library exclusively:
  - sandboxctl run delegates to Client::run_once via SocketClient by default, with a flag to use InProcessClient for testing. Acceptance: CLI prints stdout/stderr and exit code; propagates ReasonCode on error.
- SDK ergonomics:
  - Provide minimal high-level helpers (builder-style RunRequest). Acceptance: concise code in examples.
- End-to-end example:
  - Documented example driving the daemon via socket. Acceptance: works in CI once daemon implemented.

Anchors
- src/bin/sandboxctl.rs (CLI)
- src/api/client.rs (clients)
- examples/ (new)

---

---
Update (T+9): Add `sandboxctl list` UX.

CLI Behavior (MVP)
- `sandboxctl list` prints table: ID  PHASE  AGE  DESC
- Flags: `-q/--quiet` (ids only), `--all` (include Finished entries still retained), `--json` (machine-readable; mirrors library types).
- Exit codes: 0 on success, non-zero on transport/errors.

Acceptance
- With a running daemon, command returns consistent results with library list, sorted by created_at.
- Works when no sandboxes exist (prints header and nothing else; exit 0).


---

