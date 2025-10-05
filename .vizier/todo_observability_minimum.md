Thread: S7 — Observability (depends on SNAPSHOT time T and S5-S6)

Goal
Provide minimal metrics and structured logs sufficient for scheduling decisions and debugging.

Product-Level Acceptance Criteria
- Supervisor emits structured logs per sandbox id (JSON lines) including lifecycle milestones, resource samples, and exit disposition.
- Expose metrics via an optional /metrics endpoint or a file under /var/lib/sandboxd/metrics.prom for Prometheus scraping.
- Include cgroup memory.current/peak, cpu.stat, throttling, and exit status in run_once response.
