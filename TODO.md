# TODO

## SEC-042 - Richer local debugging and operator inspection surfaces
Objective:
- Improve the operator’s ability to debug backend, API, MCP, and iOS-client problems using local-first tools and inspectable surfaces.
- Build on the existing logging foundation so common failures can be understood without attaching a debugger or reading source code first.

Acceptance criteria:
- The backend exposes a practical debugging story for recent request failures, including at least one of:
  - a status-page section for recent operational failures
  - a doctor/status pointer to the most recent non-2xx or warning/error records
  - a lightweight CLI helper for tailing or summarizing recent backend issues
- API-visible failures are easier to correlate, including request id usage and clearer mapping from structured API error responses to persistent logs.
- MCP-visible failures are easier to correlate, including tool name, request id, and structured failure details in logs.
- The browser and/or docs explain how to diagnose common local problems such as:
  - bad multipart uploads
  - local Codex photo-analysis issues
  - trusted-device session or heartbeat failures
  - missing or rejected media operations
- The documentation includes exact local debug workflows and commands, such as:
  - inspecting recent operational logs
  - inspecting recent audit logs
  - filtering by request id
  - filtering by route or MCP tool
- The debugging additions stay local-first and lightweight; no cloud logging, remote observability, or heavyweight external stack is introduced.

Notes:
- Keep this section focused on operator debugging and inspectability, not on introducing a second admin application.
- Prefer boring, grep-friendly workflows and concise UI/status summaries over complex observability abstractions.
- Only print necessary in terminal.
