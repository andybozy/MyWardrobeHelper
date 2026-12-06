# Trusted Device Connections

The [v1 trust and session contract](V1_CONTRACT.md#trust-and-sessions) defines the security upgrade for the LAN API, browser and MCP bridge. AUTH-001 through AUTH-003 track runtime enforcement. The historical pairing primitives described below still permit anonymous wardrobe requests until enforcement lands. For local testing, use a throwaway data directory and bind to `127.0.0.1`.

## Current status

The iOS companion app now talks to the backend over the ordinary local JSON API plus a certificate-backed trusted-device pairing and keepalive session flow.

That is stronger than anonymous LAN access, but it is still not full mutual TLS for every request.

This document captures both the implemented model and the remaining future hardening direction.

## Goals

- keep the Rust backend as the source of truth
- stay local-first and single-binary
- support one user with a small number of trusted personal devices
- distinguish approved devices from random machines on the LAN
- support long-lived device presence instead of only one-off stateless requests
- keep the design inspectable and understandable for future Codex sessions

## Chosen direction

The project direction is:

1. operator-approved pairing
2. backend-issued device certificates
3. one persistent authenticated session per paired device
4. explicit heartbeat / keepalive
5. reconnect and duplicate-session handling

The certificate here is intended as a backend-issued device identity artifact, not as a cloud PKI product.

Mutual TLS may still be a later refinement, but the immediate design goal is certificate-backed device identity plus a persistent authenticated local session.

## Pairing model

The current pairing flow works like this:

1. A trusted operator starts from the backend machine or local browser UI.
2. The backend creates a short-lived pairing approval, such as a pairing code.
3. The iOS app presents a pairing screen where the user enters that code.
4. The backend verifies the pairing approval and issues a device certificate bundle.
5. The iOS app stores the certificate, private key, and CA bundle locally in Keychain.
7. Future persistent sessions use that certificate-backed identity instead of anonymous LAN requests.

Important properties:

- pairing approvals must expire
- approvals should be one-time use
- devices must be revocable later
- re-pairing should be possible after revocation or device reset

## Persistent session model

After pairing, the iOS app should establish one long-lived authenticated session to the backend.

The current implementation uses the normal JSON API for session open, heartbeat, and close. A dedicated socket or mutually authenticated transport may still be a later refinement, but the intended behavior is already:

- one active session per paired device
- explicit authenticated handshake
- periodic heartbeat or keepalive
- backend-side stale-session timeout
- reconnect after network drop or app foreground return
- duplicate-session handling when the same paired device reconnects

## Backend-tracked metadata

The backend should track at least:

- paired device id
- device display name
- certificate fingerprint
- created / paired time
- revoked time if applicable
- last seen time
- current connection status
- current session start time
- transport address when useful
- last disconnect reason when practical

## iOS client expectations

The iOS app should eventually provide:

- a pairing screen with code entry
- a clear paired / unpaired status
- a visible reconnect state
- honest session error messages
- secure-enough local storage for the paired-device private key and certificate

The app should not grow a second source of truth. It remains a client of the backend.

## Non-goals

This design intentionally does not include:

- cloud identity providers
- multi-user SaaS auth
- remote internet sync
- push infrastructure
- Android support

## Backend status after SEC-037

The backend now has the documented primitives for:

- short-lived pairing approval issuance
- pairing completion with backend-issued device certificates
- trusted device persistence
- backend-tracked device sessions
- session heartbeat refresh
- explicit session close
- duplicate-session replacement for the same trusted device

## Current status after SEC-038

The iOS client now has:

- pairing-code request and code-entry controls
- Keychain-backed storage for the trusted-device bundle
- trusted-session open, heartbeat, and close behavior
- reconnect on foreground return
- explicit forget-device handling

Remaining future hardening directions:

- generate the private key on-device instead of receiving it from the backend
- add full mutual TLS or another stronger transport-level proof path
- tighten device revocation and rotation workflows in the user-facing UI
