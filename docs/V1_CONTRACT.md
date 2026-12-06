# Shared v1 contract

This is the completion contract for the Rust server, its server-rendered UI, MCP, and the Apple clients. SEC-045 owns the declarations and fixtures. The [task ledger](../TASKS.md) records which protections and behaviors the running server enforces.

## Routes and callers

HTTP API paths below are relative to `/api/v1`. Every operation requires an explicit classification. A new or unclassified operation must be inaccessible until it has a policy.

| Caller | Operations | Result |
|---|---|---|
| Public | `GET /health` | Liveness with a single `status` field. |
| Enrollment | `POST /pairing/complete` | A valid, unexpired operator-issued approval allows one enrollment on an authenticated channel. |
| Session bootstrap | `POST /device-sessions/challenge`, `POST /device-sessions/open` | A challenge is bound to an enrolled device. Opening the session requires that device's proof. |
| Authenticated device | `GET /server-info` and every listed operation under `/items`, `/locations`, `/trips`, and `/tags` | Wardrobe operations and sanitized server capabilities. No local paths, certificate material or device inventory. |
| Authenticated browser | `GET /items/suggestion-bootstrap`, `POST /items/analyze-photo`, `POST /items/import-suggestion` on the local operator listener | The first-party item form may use its operator cookie. Both POSTs require the same CSRF proof as HTML mutations. |
| Session owner | `POST /device-sessions/{id}/heartbeat` and `POST /device-sessions/{id}/close` | The session ID and presented credential must belong to the same active lease. |
| Local operator | `GET` and `POST /pairing-approvals`, `GET /trusted-devices`, `GET` and `DELETE /trusted-devices/{id}`, `GET /device-sessions` | Create or inspect approvals, inspect enrollment/session inventory, or revoke a device and its sessions. |
| Browser | Local operator login and bundled static assets are public on the operator listener. All wardrobe pages and downloads require an operator session. | Mutations additionally require a valid session-bound CSRF token. |
| Local MCP client | Every advertised `wardrobe.*` tool, including health counts and photo analysis | Operator access through local STDIO or an owner-authenticated local bridge. No remote MCP tool is public. |

Use the established path spellings and collection envelopes in [OpenAPI](../openapi/openapi.json). Successful creation returns 201, reads and updates return 200, and successful deletions return 204. Health counts belong to the authenticated wardrobe interface. The server-info response exposes application and version to a paired device. Local path diagnostics belong in the operator CLI.

## Trust and sessions

The Rust binary terminates HTTPS on the external device listener. It issues a server leaf for the configured DNS name or IP and presents the chain to the local CA. The operator obtains the public CA and fingerprint locally. The HTML operator session and the MCP bridge stay on separate local listeners. TLS setup errors must fail closed before any non-loopback listener is opened.

Treat other LAN peers, including the network gateway, as capable of observing and modifying traffic. Physical devices require HTTPS with a verified certificate for the server name or IP. The local operator supplies the URL and the SHA-256 fingerprint of the trusted CA certificate (DER). The public CA DER may be imported from the operator or obtained from the server's presented certificate chain. Match it against the separately supplied fingerprint and use it as the anchor for hostname, expiry and chain validation **before sending** an approval or session credential. A changed anchor requires explicit local confirmation. Without a trusted HTTPS channel the service is available only through loopback. The physical device displays a trust error and retains its saved profile. Forwarded address headers never grant operator access.

1. The local operator issues a 12-character, uniformly random Crockford Base32 pairing code, valid for ten minutes. Return the code once at creation and omit `pairing_code` from all subsequent approval listings. The operator conveys it to the device separately. Only its hash is stored. The enrollment endpoint limits failed attempts to five per peer per ten minutes and 30 globally per ten minutes. Limit state is bounded. An approval is consumed in the same transaction that enrolls the device. Expired, invalid and already consumed codes all receive 401 `PAIRING_INVALID`. Rate limiting returns 429 `RATE_LIMITED` with `Retry-After` in seconds.
2. The new device receives its server-issued P-256 certificate and PKCS#8 private key once, over the authenticated channel. The server retains its public certificate and device status. The Apple client scopes the Keychain entry to the normalized origin (scheme, lowercased host and effective port) and trusted CA fingerprint.
3. `POST /device-sessions/challenge` takes `device_id` and returns `challenge` (32 random bytes as lowercase hex) and `expires_in_seconds: 60`. The client signs the UTF-8 bytes of `MyWardrobeHelper/v1/session\nDEVICE_ID\nCHALLENGE`, with newline bytes and no trailing newline. `POST /device-sessions/open` takes `device_id`, `challenge`, `signature_der_hex` (P-256 ECDSA with SHA-256, ASN.1 DER), `transport_kind` and optional `transport_address`. The server verifies against the enrolled key and atomically consumes the unexpired device-bound challenge before issuing a lease. An unknown device, invalid proof or consumed challenge gets 401 `SESSION_PROOF_INVALID`. Issuance is rate-limited to the same peer/global budgets as enrollment, with one outstanding challenge per device.
4. Protected requests carry `Authorization: Bearer` followed by the lease's random 256-bit hex token. The server stores its digest and checks device status and lease expiry for every request. One active lease is allowed per device. A heartbeat every 30 seconds extends the 90-second idle deadline, capped at 24 hours from session creation. Close, expiry, a new session or operator revocation invalidates the token immediately. Heartbeat requires the owner bearer and has an empty JSON object body. Close retains its `reason` body. A device can discard its local credential explicitly; the operator can revoke it with `DELETE /trusted-devices/{id}`.
5. Apple retries a dropped connection with cancellable delays of 1, 2, 4 and 8 seconds, then offers a manual retry. A closed or expired lease can reopen once with fresh proof. A revoked device, changed pin or `REPAIR_REQUIRED` stops automatic recovery. The client never forwards credentials across origins or retries a mutation automatically.

The local browser session is separate from a device lease. The operator authenticates on loopback using a one-time credential issued locally by the CLI. Keep the opaque cookie host-only, HttpOnly and SameSite=Strict, with Secure on HTTPS. It expires after 30 minutes idle or eight hours absolute. Rotate its ID on login and invalidate it on logout. Require the configured local Host, exact same Origin and a session-bound random CSRF token for form and JavaScript mutations, including logout. Forms send a hidden `csrf_token`, and JavaScript sends `X-CSRF-Token`. Reject untrusted origins, missing proof and cross-origin credentialed requests. Protect the login form with a pre-authentication CSRF token. The operator API uses this authenticated cookie on the operator listener and requires CSRF proof on mutations. The CLI can also perform operator actions directly against its owner-protected data directory. Keep the external device listener and the operator listener distinct. Serve `/media/` only after a device or operator session has authorized the read.

The loopback MCP bridge authenticates `mcp connect` using a random, private bridge credential stored under the operator's data directory with owner-only permissions. Check it before processing JSON-RPC. A loopback TCP peer address alone does not establish that identity. `mcp connect` retains its existing STDIO interface for callers.

| Successful operation | Status and response |
|---|---|
| Issue an approval / complete pairing | 201 with `PairingApproval` / `TrustedDeviceBundleResponse` |
| Issue a challenge | 200 with `challenge` and `expires_in_seconds` |
| Open / heartbeat | 201 with `DeviceSessionLeaseResponse` / 200 with `DeviceSession` |
| Close / revoke | 204 with an empty body |

| Recovery case | Status and machine code |
|---|---|
| Missing or unrecognized bearer | 401 `SESSION_REQUIRED` |
| Expired or closed lease | 401 `SESSION_EXPIRED` or `SESSION_CLOSED`; reopen once |
| Revoked device / legacy credential | 401 `DEVICE_REVOKED` or `REPAIR_REQUIRED`; stop and re-pair |
| Wrong caller scope / rejected browser origin or CSRF token | 403 `FORBIDDEN` or `CSRF_INVALID` |
| Invalid field, including null for a required value | 400 `INVALID_REQUEST` with `details.field` set to its wire name |
| Missing nested resource / uniqueness conflict | 404 with the resource's not-found code / 409 `CONFLICT` |

**Upgrade.** Legacy enrollments were issued over a channel whose authenticity was unverified. Invalidate those leases at the security migration, preserve wardrobe data and show a one-time re-pair flow. A certificate-only open request receives 401 `REPAIR_REQUIRED` during migration. The old client must be upgraded. Preserve the old local record until the replacement has been saved and read back for the selected origin. After CA rotation require confirmation and re-enrollment. Do not send a legacy device secret to probe another server.

## PATCH, validation and compatibility

An omitted property preserves its stored value. A value replaces it. JSON `null` clears an optional property. For example, `{"notes":null,"brand":"Example"}` clears notes and changes only the brand. An empty object leaves the record unchanged. These rules apply to the API, MCP, and Swift encoders. HTML edit forms express the same user intent through the backend service.

| Resource | Stored fields that reject explicit null | Clearable fields |
|---|---|---|
| Item | `name`, `needs_repair`, `usage_contexts`, `recorded_use_dates`, `condition_issues` | Optional item metadata in the PATCH schema, including `purchase_price` and `notes`. Use an empty list to clear an array. |
| Trip | `name` | Destination, start/end dates, trip type, luggage type and notes. |
| Trip item | Parent trip and item IDs come from the resource | `planned_day`, `status`, `notes`. |
| Physical tag | `tag_type`, `external_identifier`, `bound_entity_type`, `bound_entity_id` | `label`, `notes`. |

Use the item movement operation to change or clear `current_location_id`. Supplying it to item PATCH, including as null, returns 400 `USE_MOVE_ENDPOINT`. The item service derives the legacy season and wear metrics. An explicit `usage_contexts` list replaces all contexts, including when empty, and takes precedence over a simultaneous legacy `season`. A season-only update replaces the existing seasonal contexts while preserving activities. A season-only null removes those seasonal contexts. The recognized seasonal values are spring, summer, autumn, fall and winter.

Resource IDs are opaque nonempty strings. Use real Gregorian calendar dates in `YYYY-MM-DD` form, with a four-digit year also allowed for `production_date`. Timestamp fields retain the existing UTC wire representation. Prices are finite and nonnegative. The service validates input choices. Clients retain unknown response strings for display. Collections keep their named arrays, such as `{"items":[]}`, without pagination. Clients ignore extra response properties. The manual import retains the service-validated `MWH_ITEM_SUGGESTION_V1` envelope and both suggestion paths use the same validated suggestion model.

A missing resource, including a child addressed under the wrong parent, returns 404. A valid referenced entity that is incompatible with the requested operation or a uniqueness conflict returns 409. An unknown referenced ID returns 404. Malformed JSON, invalid nulls and validation errors return 400. A 401 signals an absent, expired, closed or revoked credential. A 403 signals an authenticated caller outside its allowed scope or failed CSRF validation. Internal failures return 500 with a public message. Each API error has a stable code, human message, optional structured details and a request ID matching the `X-Request-ID` response header.

```json
{"error":{"code":"INVALID_REQUEST","message":"The item name is required.","details":{"field":"name"},"request_id":"example-request"}}
```

Clients use the code, status and structured fields to choose recovery behavior. Messages may be translated. The server may add optional response fields under v1. Changing a required property, type or meaning requires a migration or a versioned endpoint. Clients that previously sent null as a synonym for omission must omit unchanged properties before switching to PATCH clearing.

MCP domain failures return `isError: true`, human-readable text content and `structuredContent.error` with the same code, message, optional details and request ID. JSON-RPC parsing, method and protocol failures retain their JSON-RPC error shape.

Date fields accept actual Gregorian dates from years 0001 through 9999. Production dates also accept a year alone. When updating a trip date, the effective end must equal or follow the effective start if both are valid. Omission preserves previously stored text, including historical malformed dates. [Calendar fields and errors](API.md#calendar-dates)

## Media

| Operation | Contract |
|---|---|
| Item media upload | One to eight files. JPEG, PNG, HEIC and HEIF images up to 20 MiB each. MP4 and QuickTime video up to 128 MiB each. At most 256 MiB of file bytes and 257 MiB of total multipart body. |
| Photo analysis | Exactly one JPEG or PNG up to 20 MiB, with up to 1 MiB of multipart overhead. Both analysis paths validate the suggestion returned to the user. |
| Analysis capacity and deadlines | Two admissions per backend process. HTTP allows 60 seconds for the upload, then 60 seconds for the external command. Its structured response is limited to 128 KiB. Exhausted capacity, timeout, unavailable CLI and unsuccessful analysis have distinct stable codes. [Analysis errors](API.md#media-upload-and-download) |
| Multipart fields | Repeat the binary `file` part for each file and optionally send one shared text `caption`. Use the verified bytes when the part MIME is missing or `application/octet-stream`. An explicit conflicting MIME is rejected. |
| Rejection | 400 `INVALID_MULTIPART` for malformed bodies, 400 `INVALID_FILE_COUNT` for count, 413 `MEDIA_TOO_LARGE` for a byte limit, 415 `UNSUPPORTED_MEDIA_TYPE` for unsupported or inconsistent content. A failed request publishes no files or rows. |
| Download | Authorize before opening a file. Derive MIME and storage extension from the verified bytes. Serve verified allowlisted types with `Content-Disposition: inline`, `X-Content-Type-Options: nosniff` and `Content-Security-Policy: default-src 'none'; sandbox`. Refuse unverified legacy content with 415. |
| Video ranges | Full GET returns 200. One satisfiable byte range returns 206 with `Content-Range` and length. Unsatisfiable or multiple ranges return 416 with `Content-Range: bytes */SIZE`. |

One MiB is 1,048,576 bytes. Byte limits are inclusive. Stream or spool files with bounded memory. Cancelled or interrupted requests discard their staged files. A multi-file request commits all its files together. The filename supplied by the client is display metadata.
