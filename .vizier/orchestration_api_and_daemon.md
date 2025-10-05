Update (T+4): Honor timeout semantics end-to-end; reflect phase logging; keep parity with InProcessClient.

- Socket protocol MVP must transmit timeout_secs and map Timeout to exit_code=None, reason=Timeout with partial stdout/err. Acceptance: long-running command via socket times out at requested deadline; daemon ensures teardown runs.
- Eventual phase visibility:
  - Plan for optional phase event stream over the same socket (later); for now, ensure phases are logged on server side and can be correlated by sandbox_id in responses.
- Error mapping consistency:
  - Ensure spawn failures and non-zero exits map to ReasonCode::ExecFailed identically to in-process path. Acceptance: parity tests cover spawn error and non-zero exit cases.
- Tests:
  - Integration tests that start sandboxd, run run_once over socket with: success, non-zero exit, timeout, and spawn failure. Compare RunOutcome to InProcessClient results (modulo sandbox_id).

---

