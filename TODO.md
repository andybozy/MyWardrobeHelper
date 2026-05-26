# TODO

## SEC-036 - Trusted device pairing, certificates, and resilient local sessions
Summary:
- Design and implement a stronger local-device connection model for long-lived iOS companion sessions instead of relying only on ad hoc stateless HTTP requests.
- Add explicit trusted-device pairing and certificate-backed or equivalently strong local authentication so the backend can distinguish approved devices cleanly.
- Add a persistent per-device session transport with heartbeat/keepalive, disconnect detection, and reconnect behavior suitable for real local-network use.
Acceptance criteria:
- The backend has a documented trusted-device pairing model for the local-first product, including device identity, approval flow, revocation direction, and re-pairing behavior.
- The system supports a stronger local trust mechanism such as backend-issued device certificates, mutual TLS, pinned local credentials, or another clearly justified equivalent, rather than leaving future trust entirely implicit.
- The backend can maintain one persistent authenticated session per paired device, whether via a dedicated socket, stream, or another long-lived local transport that is clearly documented.
- The persistent per-device connection includes explicit heartbeat or keepalive behavior, stale-session cleanup, reconnect semantics, and duplicate-session handling when the same device reconnects.
- The backend tracks useful connection metadata such as paired device identity, certificate or credential fingerprint, last seen time, current session status, transport address, and recent disconnect reason where practical.
- The iOS app has a clear pairing and reconnect flow that fits the local-first product and does not depend on cloud services.
- The design preserves the Rust backend as the source of truth and remains local-first, single-binary, and easy to inspect.
- The transport and trust behavior are documented clearly in `README.md`, `docs/API.md`, `docs/IOS.md`, and a dedicated connection or security doc if needed.
- Tests cover pairing and persistent-session lifecycle behavior where practical, including keepalive expiry and reconnect cases.
Notes:
- Treat “one socket per paired device” as a strong candidate direction, not a fixed requirement if another persistent local transport fits better.
- Keep the scope local-only for now: no cloud identity provider, no multi-user SaaS auth layer, and no unnecessary remote infrastructure.
- Prefer a design that can evolve cleanly into device trust revocation, certificate rotation, and session introspection later.
