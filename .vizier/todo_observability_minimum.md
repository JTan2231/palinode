Thread: S7 — Observability (depends on SNAPSHOT time T and S5-S6)

Goal
Provide minimal metrics and structured logs sufficient for scheduling decisions and debugging.

Product-Level Acceptance Criteria
- Supervisor emits structured logs per sandbox id (JSON lines) including lifecycle milestones, resource samples, and exit disposition.
- Expose metrics via an optional /metrics endpoint or a file under /var/lib/sandboxd/metrics.prom for Prometheus scraping.
- Include cgroup memory.current/peak, cpu.stat, throttling, and exit status in run_once response.
Update (T+2): RuntimeMetrics struct exists; logging subsystem placeholder present. No structured logs or export.

Next Increments (Product-Level)
- Structured per-sandbox logs:
  - Emit JSONL logs for lifecycle phases, limit applications, exec start/exit, and teardown outcome. Acceptance: log file per sandbox id under configured log_dir.
- Metrics in responses and on-disk:
  - Include sampled metrics in RunOutcome and write a summary metrics.json alongside logs. Acceptance: file contains cpu/memory/io stats.
- Optional Prometheus exposure (deferred OK):
  - Write a cumulative metrics.prom under state_dir for scraping. Acceptance: basic counters and gauges appear.

Anchors
- logging.rs (emitter)
- metrics.rs (structs)
- daemon/supervisor.rs (log hooks)

---


---
Update (T+7): Phase logs via tracing present; metrics still defaults

Next Increments
- JSONL per-sandbox logs (see S7 plan): write to config.log_dir with phase transitions and outcome line.
- Include basic timings in RunOutcome.metrics (total_runtime, teardown_ms) sourced from runtime hooks.
- Add a tiny metrics.prom under state_dir with counters total_runs, total_timeouts, total_failures.


---


---
T+8 plan: Minimum viable observability.
- Per-sandbox JSONL log under state/log dir capturing phases, pid, timings, exit_code, reason.
- Metrics: populate start/end timestamps and durations in RunOutcome; expose counters for successes/failures/timeouts.
- Surface log path in responses for discoverability.
Acceptance: logs present for run_once; fields validated in tests; Metrics non-defaulted in success/timeout paths.

---

---
Update (T+9): Treat ListSandboxes as part of the minimum operator observability.

- Surfaces a coarse inventory of active sandboxes without requiring log scraping.
- Ensure summaries include timestamps to enable simple age/uptime views.


---

---
Update (T+10): Per-sandbox JSONL logs and basic metrics landed. CLI surfaces log_path and timings.
Next:
- Expand metrics to include per-phase counters and durations; consider Prometheus exposition behind a feature.
- Document log file layout and retention policy; expose log directory via CLI help.
Acceptance:
- Metrics summary includes exec count, failures, timeouts; logs rollover strategy defined.
Anchors: src/logging.rs, src/metrics.rs, sandboxctl output.

---

