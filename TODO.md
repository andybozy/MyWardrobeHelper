# TODO

## SEC-037 - Backend trusted-device pairing and persistent session primitives
Summary:
- Implement the backend primitives needed for the trusted-device connection model defined in `SEC-036`.
- Add pairing-code issuance/consumption, device records, certificate issuance or verification logic, and a persistent session manager.
Acceptance criteria:
- The backend can issue and validate short-lived pairing approvals.
- The backend can register and persist trusted devices with certificate-backed identity metadata.
- The backend can accept one persistent authenticated session per paired device and track connection state.
- The backend enforces keepalive or heartbeat expiry and duplicate-session handling.
- Tests cover backend pairing/session lifecycle behavior where practical.
Notes:
- Keep this section focused on the Rust backend and its documented contracts.

## SEC-038 - iOS trusted-device pairing and persistent session client
Summary:
- Implement the iOS-side pairing, certificate storage, and persistent session behavior against the backend connection model defined in `SEC-036`.
- Integrate the pairing and reconnect flow into the native connection screen without introducing cloud dependencies.
Acceptance criteria:
- The iOS app can complete trusted-device pairing against the backend.
- The iOS app can store its paired-device identity securely enough for the chosen local trust model.
- The iOS app can establish and maintain a persistent authenticated session with reconnect behavior.
- The iOS docs describe the pairing and reconnect flow honestly.
- The documented iOS build validation path still passes.
Notes:
- Keep this section focused on the native client and its connection UX, not broader sync or push-notification features.
