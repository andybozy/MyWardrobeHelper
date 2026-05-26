# TODO

## SEC-034 - Physical tag editing and deletion parity
Summary:
- Add a safe backend path for updating or removing physical tags after registration.
- Bring API, MCP, and docs into parity for the full physical-tag lifecycle.
Acceptance criteria:
- A user or Codex can update a tag's label, notes, or binding through the backend.
- A user or Codex can delete a physical tag cleanly.
- API and MCP docs describe the update/delete behavior and error cases.
- Tests cover the updated physical-tag lifecycle behavior.
Notes:
- Keep this section focused on the tag lifecycle itself, not scanner integrations.

## SEC-036 - Trusted device pairing, certificates, and resilient local sessions
Summary:
- Design and implement a stronger local-device connection model for long-lived iOS companion sessions instead of relying only on ad hoc stateless HTTP requests.
- Add explicit trusted-device pairing and certificate-backed or equivalently strong local authentication so the backend can distinguish approved devices cleanly.
- Add a persistent per-device session transport with heartbeat/keepalive, disconnect detection, and reconnect behavior suitable for real local-network use.
Acceptance criteria:
- The backend has a documented trusted-device pairing model for the local-first product, including device identity, approval flow, and revocation direction.
- The system supports a stronger local trust mechanism such as backend-issued device certificates, pinned local credentials, or another clearly justified equivalent, rather than leaving future trust entirely implicit.
- A paired iOS device can establish a persistent authenticated session to the backend using a per-device connection model instead of only one-off requests.
- The persistent session includes explicit keepalive or heartbeat behavior plus stale-session cleanup and reconnect semantics.
- The backend tracks useful connection metadata such as device identity, last seen time, and current connection status.
- The transport and trust behavior are documented clearly in `README.md`, `docs/API.md`, `docs/IOS.md`, and a dedicated connection or security doc if needed.
- The design preserves the Rust backend as the source of truth and remains local-first, single-binary, and easy to inspect.
- Tests cover pairing/session lifecycle behavior where practical.
Notes:
- Treat “one socket per paired device” as a possible implementation direction, not a fixed requirement if another persistent local transport fits better.
- Keep the scope local-only for now: no cloud identity provider, no multi-user SaaS auth layer, and no unnecessary remote infrastructure.
