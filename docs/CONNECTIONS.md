# Trusted Device Connections

The [v1 trust and session contract](V1_CONTRACT.md#trust-and-sessions) defines the operator, Apple device and MCP trust boundaries. Follow [the task ledger](../TASKS.md) for runtime availability.

## Local operator sign-in

Start the backend and use the exact loopback URL printed at startup. In a separate local terminal, run the following command using the same data directory as the backend.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator login
```

Set `wardrobe_data` to the operator's data directory. Enter the returned credential on the sign-in page. It expires after ten minutes and can be used once. Issuing another replaces the previous credential. The browser session uses a host-only, HttpOnly, SameSite=Strict cookie. It expires after 30 minutes idle or eight hours total.

The browser gets a separate, ten-minute sign-in cookie and matching form token. Successful verification consumes the sign-in token and authenticated sign-in rotates the session cookie. Forms, including sign-out and file upload, use a token tied to that session. If a form token expires, reload the page and try again. A cookie stays on the configured loopback host and uses `HttpOnly` and `SameSite=Strict`. The operator listener uses loopback HTTP. The HTTPS device listener uses bearer authentication.

## Create and redeem an approval

1. From the signed-in browser, open **Pair a device** to issue an approval. A local operator can also submit `POST /api/v1/pairing-approvals` with the session cookie, exact loopback `Origin` and `X-CSRF-Token` from the form for that session.
2. Transfer the displayed 12-character code to the Apple device. The backend displays it once, stores its digest and omits the code from later approval listings.
3. Enter the code in the companion app. An approval lasts ten minutes. Completing enrollment consumes the approval and creates one trusted device in the same database transaction. The external HTTPS connection delivers the certificate and private key once. The Mac and simulator can enroll through the HTTP loopback server on the same host.

Invalid, expired and consumed codes return `PAIRING_INVALID`. Enrollment limits failures to five per actual peer and 30 globally in a ten-minute window. When a limit is reached, wait the number of seconds in `Retry-After`. The operator can inspect trusted device and session inventory through the local authenticated API.

## Enable HTTPS for a device on your network

Set `wardrobe_tls_name` to the LAN DNS name or IP address that the device will use for the server URL. Start the server and run the trust commands locally with the same data directory.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" --lan --tls-name "$wardrobe_tls_name" run
```

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator trust
cargo run --locked --release -- --data-dir "$wardrobe_data" operator ca > wardrobe-ca.der
```

By default, the browser and local device API use HTTP on loopback port 8787, MCP uses loopback port 8788, and the external device API uses HTTPS on port 8789. A custom base port shifts the operator, MCP and external HTTPS ports together. The `operator trust` command prints the SHA-256 fingerprint of the public CA certificate. The optional `operator ca` command writes the public certificate in DER form. Verify the fingerprint through the separate local terminal channel before entering a pairing code. The app verifies the CA, server name and chain before sending your approval or device credentials.

Fresh CA certificates declare certificate-signing and revocation-list-signing Key Usage. A strict TLS client can reject a legacy CA that lacks those extensions. The server preserves an existing pinned certificate. If a replacement CA is explicitly chosen, verify its new fingerprint locally and enroll the companion again. For the offline repair procedure, the required fingerprint checks and rollback commands, see [local storage and recovery](STORAGE.md).

## Session availability and upgrade

The backend issues a challenge for an enrolled device. The device signs it with its private key, the backend verifies the signature and the challenge is consumed in the same transaction that opens the lease. Send the bearer with protected requests. The heartbeat extends the lease for up to 90 seconds of idle time, capped at 24 hours from creation. Close and operator revocation invalidate the lease immediately. A valid lease can close only its own session. The session reports `http` on loopback and `https` on the device listener.

The proof migration preserves wardrobe data and device history. It retires existing approvals and marks previously enrolled devices for re-pairing. Issue a new code and use an updated companion. A saved local credential is retained until the replacement for that verified origin is saved. [Trust and migration details](V1_CONTRACT.md#trust-and-sessions)

Closing an active session returns HTTP 204. Reusing the closed bearer returns HTTP 401 with `SESSION_CLOSED`. A live bearer aimed at a different session ID returns HTTP 403 with `FORBIDDEN`, including when the supplied ID is unknown.
