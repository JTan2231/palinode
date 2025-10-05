Update (T+4): Timeouts, phase logging, outcomes, and tests added on host exec path.
- Runtime.execute now emits phase transitions via tracing and enforces optional timeout derived from RunRequest.timeout_secs. Outcomes distinguish: success (reason=None), non-zero exit (reason=ExecFailed), spawn failure (reason=ExecFailed with stderr), and timeout (reason=Timeout; exit_code=None). Teardown errors are propagated; work dir removal verified by tests.

Immediate Next Increments (Product-Level):
- Cancellation API:
  - Expose a cancel handle/token on run_once to allow caller-initiated termination; Acceptance: invoking cancel transitions to Teardown, returns Timeout/Cancelled-equivalent reason, and invariants hold.
- Phase visibility to clients:
  - Surface phase transitions to consumers (event stream or status polling). Acceptance: client can observe the sequence without reading logs.
- Per-phase timings in metrics:
  - Populate RuntimeMetrics with durations for prepare/launch/run/teardown; Acceptance: response includes non-zero timings consistent with logs.
- Harden teardown on failures:
  - Guarantee teardown executes on all error branches (including internal I/O/join). Acceptance: tests assert no residual work dir on spawn error and on forced kill.
- Prepare integration of namespaced exec/rootfs:
  - Define contract so switching executor from host to namespace is transparent to clients; Acceptance: same API/phase semantics preserved when isolation lands.

Anchors: daemon/runtime.rs (execute), daemon/exec.rs (timeout/kill), teardown.rs (guarantees), metrics.rs (timings), api/mod.rs (phase events).

---

