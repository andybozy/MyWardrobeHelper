# Trusted Device Connections

The [v1 trust and session contract](V1_CONTRACT.md#trust-and-sessions) defines the operator, Apple device and MCP trust boundaries. Follow [the task ledger](../TASKS.md) for runtime availability.

## Local operator sign-in

Start the backend and use the exact loopback URL printed at startup. In a separate local terminal, run the following command using the same data directory as the backend.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator login
```

Set `wardrobe_data` to the operator's data directory. Enter the returned credential on the sign-in page. It expires after ten minutes and can be used once. Issuing another replaces the previous credential. The browser session uses a host-only, HttpOnly, SameSite=Strict cookie. It expires after 30 minutes idle or eight hours total.

## Create and redeem an approval

1. From the signed-in browser, open **Pair a device** to issue an approval. A local operator can also submit `POST /api/v1/pairing-approvals` with that session and the loopback origin.
2. Transfer the displayed 12-character code to the Apple device. The backend displays it once, stores its digest and omits the code from later approval listings.
3. Enter the code in the companion app. An approval lasts ten minutes. Completing enrollment consumes the approval and creates one trusted device in the same database transaction. The encrypted device connection delivers the certificate and private key once. The Mac and simulator can use the loopback server on the same host when the companion transport is available.

Invalid, expired and consumed codes return `PAIRING_INVALID`. Enrollment limits failures to five per actual peer and 30 globally in a ten-minute window. When a limit is reached, wait the number of seconds in `Retry-After`. The operator can inspect trusted device and session inventory through the local authenticated API.

## Session availability and upgrade

Health remains public. Device API operations require an active lease. The transitional certificate-only open endpoint returns `REPAIR_REQUIRED`. AUTH-002 adds challenge proof, usable leases, revocation and the opt-in LAN HTTPS listener. AUTH-003 adds session-bound CSRF proof to browser mutations. Browser and local MCP workflows work through the loopback stack.

The operator-login migration retires previously issued approvals and retains their history. Issue a new code after upgrading. Device-key recovery follows the existing CA identity and the [v1 migration policy](V1_CONTRACT.md#trust-and-sessions).
