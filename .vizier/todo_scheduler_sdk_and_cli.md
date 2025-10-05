Thread: S9 — Scheduler/SDK Integration (depends on SNAPSHOT time T and S6)

Goal
Provide a thin client and CLI to drive sandboxd from agent frameworks and CI.

Product-Level Acceptance Criteria
- CLI: sandboxctl run --image base-minimal --cpu 1 --mem 512M -- /usr/bin/python3 /agent/task.py communicates via /run/sandboxd.sock.
- SDK: minimal library in Rust (and later Python) offering create/run/destroy wrappers with typed responses.
- Example integration script for CI that runs unit tests inside sandboxes.

Pointer-Level Anchors
- Binaries: src/bin/sandboxctl.rs (CLI); lib crate exposing client API under src/client.rs.
