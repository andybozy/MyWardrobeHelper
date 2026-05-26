# TODO

## SEC-039 - Comprehensive local logging, audit trail, and diagnostics
Summary:
- Add a real local logging system for the Rust backend so runtime behavior is observable during normal use, debugging, and future incident review.
- Emit structured operational logs across CLI startup, configuration loading, database migration, HTTP/UI/API requests, MCP requests, pairing/session lifecycle, and filesystem media operations.
- Add a separate audit-style trail for important state-changing actions so the user can later understand what changed, when, and through which surface.
- Make the logging story local-first and inspectable, with deterministic file locations under the external data directory and clear documentation for operators.
Acceptance criteria:
- The backend writes structured logs with at least timestamp, level, subsystem/target, and message for normal runtime behavior.
- Logs are emitted both to the terminal and to persistent local files under a documented path such as `.data/logs/`.
- The log file layout is deterministic and does not depend on the developer's home directory or external services.
- The backend supports configurable log verbosity through CLI flags, config, environment variables, or another clearly documented local mechanism.
- HTTP requests and JSON API requests include enough request context in logs to debug failures, including route, status, duration, and a correlation or request identifier where practical.
- MCP requests and tool calls are logged with tool name, success/failure, duration, and request identifiers where practical, without exposing secrets.
- Important state-changing operations produce audit-style events, including at least:
  - item create/update/move
  - item media attach
  - location create
  - trip create/update and trip-item add/update/delete
  - physical tag create/update/delete/resolve where relevant
  - trusted-device pairing and session open/heartbeat/close once those features are active
- Sensitive values are redacted or omitted from persistent logs, including at least:
  - private keys
  - session tokens
  - certificate PEM blobs when full contents are unnecessary
  - pairing approvals or other short-lived secrets when full values would weaken trust
- The log system has a documented retention or rotation policy, even if the first implementation is deliberately simple.
- The local status or doctor surface exposes enough logging information to locate current log files and understand the configured log level.
- `README.md` and a dedicated logging or diagnostics doc explain:
  - where logs live
  - how to raise/lower verbosity
  - how to inspect recent failures
  - what is operational logging versus audit logging
- Tests cover the logging configuration and at least some representative log/audit emission behavior where practical.
Notes:
- Keep the implementation local-first and lightweight; do not add a remote logging SaaS or cloud dependency.
- Prefer structured, boring, grep-friendly output over clever logging abstractions.
- Treat audit events as user-visible historical evidence, not just developer debug noise.
- The design should leave room for later per-device connection diagnostics from `SEC-036` through `SEC-038` without rewriting the logging foundation.
