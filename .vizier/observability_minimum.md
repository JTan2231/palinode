Update (T+4): Phase transitions now logged via tracing in runtime; metrics still defaulted.

Immediate Next Increments (Product-Level):
- Structured JSONL emitter:
  - Wrap tracing with a per-sandbox JSONL sink that writes to log_dir/<sandbox-id>.log. Include fields: timestamp, phase, sandbox_id, reason (when known), and basic execution stats. Acceptance: file exists for each run with at least 5 phase entries.
- Metrics population (timings):
  - Populate RuntimeMetrics with per-phase durations and total runtime; Acceptance: RunOutcome.metrics includes non-zero durations; metrics.json written alongside logs.
- Log correlation:
  - Ensure sandbox_id is present in every log line; Acceptance: grepping by id reconstructs lifecycle.
- Prometheus (optional):
  - Export total_runs, total_timeouts, total_failures as counters under state_dir/metrics.prom. Acceptance: file contains updated counters after runs.

Anchors: logging.rs (emitter), metrics.rs (durations), daemon/runtime.rs (phase hooks), config.log_dir.

---

