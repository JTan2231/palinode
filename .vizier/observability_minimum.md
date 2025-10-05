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


---
T+8 plan: Minimum viable observability.
- Per-sandbox JSONL log under state/log dir capturing phases, pid, timings, exit_code, reason.
- Metrics: populate start/end timestamps and durations in RunOutcome; expose counters for successes/failures/timeouts.
- Surface log path in responses for discoverability.
Acceptance: logs present for run_once; fields validated in tests; Metrics non-defaulted in success/timeout paths.

---


---
T+10 update — Per-sandbox logs and timings landed

Completed:
- JSONL per-sandbox logs via logging::SandboxLog; phases and exec outcomes recorded.
- API surfaces log_path in RunOutcome and StatusResponse; CLI prints path.
- RuntimeMetrics now records execution/teardown/total durations; CLI prints when present.

Next:
- Add per-phase timings and counters; consider Prometheus/textfile exposition or integrate with existing metrics output if present.
- Document log file retention/rotation expectations.
- Ensure logs/metrics are included in Status summaries written to disk and discoverable via CLI.


---

