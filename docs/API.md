# API

## Current stage

The JSON API foundation is available under `/api/v1`. It currently covers:

- health and runtime info
- item list/create/get/update/delete
- richer item lifecycle, acquisition, care, condition, fit, and usage-context metadata
- item photo analysis for field suggestions
- external ChatGPT suggestion bootstrap and pasted-suggestion import
- item move and movement history
- item media list/upload/delete
- location list/create/get
- trip list/create/get/update
- trip item list/create/update/delete
- physical tag list/create/get/update/delete/resolve
- trusted device pairing and backend session primitives
- shared item filtering via query parameters
- a stable JSON error envelope

## Versioning

- The [shared v1 contract](V1_CONTRACT.md) defines route roles, nullable PATCH fields, error codes, media limits and the device enrollment upgrade. The [OpenAPI document](../openapi/openapi.json) describes the implemented operations.
- Run `cargo test --locked --all-features contract_` for the HTTP route, Rust serialization, OpenAPI and MCP declaration checks. Apple tests use the same examples in `tests/fixtures/contracts/`.
- Base path: `/api/v1`
- Content type: `application/json`
- Multipart uploads: `multipart/form-data`
- Versioning strategy: additive changes within `v1`, new base path for breaking changes later

The local listener at `http://127.0.0.1:8787` accepts operator and paired device requests. `--lan --tls-name NAME` starts the separate device-only HTTPS listener on port 8789 by default. MCP stays on loopback at port 8788. A custom base port shifts the three listeners together. Use `operator trust` and `operator ca` with the running server's data directory to obtain the CA fingerprint and public DER certificate. [Connection guide](CONNECTIONS.md)

Operator cookies authorize approval and device/session inventory and the three browser suggestion operations on the local listener. Wardrobe routes and device media downloads accept the lease via `Authorization: Bearer TOKEN`. The external listener accepts only device calls. Forwarded address and protocol headers do not determine the caller's authority or the listener type.

Cookie-authenticated mutations require the exact configured `Origin` and an `X-CSRF-Token` matching the current session. The first-party suggestion page sends this header on its JSON and multipart requests. A missing or mismatched proof returns `403 CSRF_INVALID` with the correlated API error envelope. Read-only cookie calls and device bearer authentication follow their own scopes.

Operational note:

- HTTP responses now include `x-request-id` for easier correlation with `.data/logs/operations.log`

## Implemented endpoints

Health and runtime:

- `GET /api/v1/health`
- `GET /api/v1/server-info`

Items:

- `GET /api/v1/items`
- `POST /api/v1/items`
- `POST /api/v1/items/analyze-photo`
- `GET /api/v1/items/suggestion-bootstrap`
- `POST /api/v1/items/import-suggestion`
- `GET /api/v1/items/:id`
- `PATCH /api/v1/items/:id`
- `DELETE /api/v1/items/:id`
- `POST /api/v1/items/:id/move`
- `GET /api/v1/items/:id/movements`

Item media:

- `GET /api/v1/items/:id/media`
- `POST /api/v1/items/:id/media`
- `DELETE /api/v1/items/:id/media/:media_id`

Locations:

- `GET /api/v1/locations`
- `POST /api/v1/locations`
- `GET /api/v1/locations/:id`

Nested locations are created by passing `parent_id` when creating a location.

Trips:

- `GET /api/v1/trips`
- `POST /api/v1/trips`
- `GET /api/v1/trips/:id`
- `PATCH /api/v1/trips/:id`

Trip items:

- `GET /api/v1/trips/:id/items`
- `POST /api/v1/trips/:id/items`
- `PATCH /api/v1/trips/:id/items/:trip_item_id`
- `DELETE /api/v1/trips/:id/items/:trip_item_id`

A packing entry belongs to a single trip. PATCH and DELETE return 404 with `TRIP_NOT_FOUND` for an unknown trip or `TRIP_ITEM_NOT_FOUND` for an absent entry in that trip. Both errors identify the requested `trip_id` and `trip_item_id`. DELETE returns 204 once for the removed entry.

Tags:

- `GET /api/v1/tags`
- `POST /api/v1/tags`
- `GET /api/v1/tags/:id`
- `PATCH /api/v1/tags/:id`
- `DELETE /api/v1/tags/:id`
- `POST /api/v1/tags/resolve`

Trusted device pairing and session primitives:

- `GET /api/v1/pairing-approvals`
- `POST /api/v1/pairing-approvals`
- `POST /api/v1/pairing/complete`
- `GET /api/v1/trusted-devices`
- `GET /api/v1/trusted-devices/:id`
- `DELETE /api/v1/trusted-devices/:id`
- `GET /api/v1/device-sessions`
- `POST /api/v1/device-sessions/challenge`
- `POST /api/v1/device-sessions/open`
- `POST /api/v1/device-sessions/:id/heartbeat`
- `POST /api/v1/device-sessions/:id/close`

## Response shape

`GET /api/v1/health`

```json
{
  "status": "ok"
}
```

## Calendar dates

Item acquisition, cleaning, repair and recorded-use dates use Gregorian `YYYY-MM-DD` with years 0001 through 9999. The production date also accepts a four-digit year. For example, `2024-02-29` is valid and `2023-02-29` returns HTTP 400 with `INVALID_REQUEST` and the affected field in `details.field`. Both item-suggestion paths validate these fields before returning a suggestion.

Trips use the same calendar. A trip can begin and end on the same day. When both bounds are known, an end before the start returns an error on `end_date`. PATCH compares a changed date with the saved opposite bound and accepts JSON null to clear a bound. Existing invalid text in an omitted field remains readable and can be corrected independently. The packing entry's `planned_day` and an item's `remembered_last_used` accept free text.

## Diagnostics

- HTTP request records include a `request_id`, the matched route pattern, status and duration.
- Use the `x-request-id` response header to correlate a client-visible failure with the backend operation log.
- Failed requests record the machine-readable `error_code`. Unexpected failures also record a diagnostic category in the private `sanitized_cause` field. Use the request ID to find it in `operations.log`.
- State-changing API calls also emit audit records under `.data/logs/audit.log`.

`GET /api/v1/server-info`

The item, location and trip counts require an active device session. An anonymous request returns HTTP 401 with `SESSION_REQUIRED`. Use `GET /api/v1/health` for an anonymous readiness check.

```json
{
  "application": "MyWardrobeHelper",
  "version": "0.1.0",
  "item_count": 3,
  "location_count": 2,
  "trip_count": 1
}
```

`GET /api/v1/items`

```json
{
  "items": [
    {
      "id": "item-1779734473705-0",
      "name": "Weekend Coat",
      "category": "Outerwear",
      "subcategory": null,
      "brand": "Example",
      "size": null,
      "color_primary": null,
      "color_secondary": null,
      "material": null,
      "season": null,
      "usage_contexts": [],
      "formality": null,
      "status": null,
      "lifecycle_state": null,
      "current_location_id": null,
      "remembered_last_used": null,
      "recorded_use_dates": [],
      "last_used_on": null,
      "wear_count": 0,
      "production_date": null,
      "acquired_on": null,
      "purchase_price": null,
      "cost_per_wear": null,
      "acquisition_source": null,
      "provenance_type": null,
      "care_instructions": null,
      "last_cleaned_on": null,
      "last_repaired_on": null,
      "needs_repair": false,
      "condition_level": null,
      "condition_issues": [],
      "fit_notes": null,
      "alteration_notes": null,
      "notes": null,
      "created_at": "2026-05-25 18:41:13",
      "updated_at": "2026-05-25 18:41:13"
    }
  ]
}
```

`PATCH /api/v1/items/:id`

Send only the fields that changed. For example, `{"brand":"Example","notes":null}` sets the brand and clears the notes in one transaction. Other clients can update different fields on the same record without overwriting this edit. Empty arrays clear list fields. Change a garment's location through its move endpoint. Trips, packing entries and physical tags follow the same update rules. [Field rules and compatibility](V1_CONTRACT.md#patch-validation-and-compatibility)

Request:

```json
{
  "brand": "Example",
  "status": "ready"
}
```

Response: `200 OK`

```json
{
  "id": "item-1779734473705-0",
  "name": "Weekend Coat",
  "category": "Outerwear",
  "subcategory": null,
  "brand": "Example",
  "size": null,
  "color_primary": null,
  "color_secondary": null,
  "material": null,
  "season": null,
  "usage_contexts": [],
  "formality": null,
  "status": "ready",
  "lifecycle_state": null,
  "current_location_id": null,
  "remembered_last_used": null,
  "recorded_use_dates": [],
  "last_used_on": null,
  "wear_count": 0,
  "production_date": null,
  "acquired_on": null,
  "purchase_price": null,
  "cost_per_wear": null,
  "acquisition_source": null,
  "provenance_type": null,
  "care_instructions": null,
  "last_cleaned_on": null,
  "last_repaired_on": null,
  "needs_repair": false,
  "condition_level": null,
  "condition_issues": [],
  "fit_notes": null,
  "alteration_notes": null,
  "notes": null,
  "created_at": "2026-05-25 18:41:13",
  "updated_at": "2026-05-25 18:59:01"
}
```

`GET /api/v1/items/:id/media`

```json
{
  "media": [
    {
      "id": "media-1779736001000-0",
      "item_id": "item-1779734473705-0",
      "media_kind": "image",
      "relative_file_path": "media/items/item-1779734473705-0/media-1779736001000-0.jpg",
      "original_filename": "coat.jpg",
      "mime_type": "image/jpeg",
      "file_size_bytes": 16,
      "duration_ms": null,
      "width": null,
      "height": null,
      "caption": "Front view",
      "sort_order": 0,
      "created_at": "2026-05-25 18:59:01"
    }
  ]
}
```

`POST /api/v1/items/analyze-photo`

Request:

- content type: `multipart/form-data`
- field: `file`
- accepted input: one image file

Response: `200 OK`

```json
{
  "suggestion": {
    "name": "Camel Wool Coat",
    "category": "Outerwear",
    "subcategory": "Coat",
    "brand": null,
    "size": null,
    "color_primary": "Camel",
    "color_secondary": null,
    "material": "Wool",
    "season": "Winter",
    "usage_contexts": ["winter"],
    "formality": "Smart Casual",
    "status": null,
    "lifecycle_state": null,
    "remembered_last_used": null,
    "recorded_use_dates": [],
    "production_date": null,
    "acquired_on": null,
    "purchase_price": null,
    "acquisition_source": null,
    "provenance_type": null,
    "care_instructions": null,
    "last_cleaned_on": null,
    "last_repaired_on": null,
    "needs_repair": null,
    "condition_level": "good",
    "condition_issues": ["minor pilling"],
    "fit_notes": "Relaxed overcoat fit.",
    "alteration_notes": null,
    "notes": "Long wool overcoat.",
    "summary": "The image appears to show a camel wool coat.",
    "warnings": []
  }
}
```

`GET /api/v1/items/suggestion-bootstrap`

Response: `200 OK`

```json
{
  "format": "MWH_ITEM_SUGGESTION_V1",
  "prompt": "You are helping me catalog one wardrobe item in MyWardrobeHelper.\n\nWhen I send one photo..."
}
```

`POST /api/v1/items/import-suggestion`

Request:

```json
{
  "content": "```json\n{\n  \"format\": \"MWH_ITEM_SUGGESTION_V1\",\n  \"suggestion\": {\n    \"name\": \"White Linen Shirt\",\n    \"category\": \"Tops\",\n    \"subcategory\": null,\n    \"brand\": null,\n    \"size\": null,\n    \"color_primary\": \"White\",\n    \"color_secondary\": null,\n    \"material\": \"Linen\",\n    \"season\": \"Summer\",\n    \"usage_contexts\": [\"summer\", \"resort\"],\n    \"formality\": null,\n    \"status\": null,\n    \"lifecycle_state\": null,\n    \"remembered_last_used\": null,\n    \"recorded_use_dates\": [],\n    \"production_date\": null,\n    \"acquired_on\": null,\n    \"purchase_price\": null,\n    \"acquisition_source\": null,\n    \"provenance_type\": null,\n    \"care_instructions\": null,\n    \"last_cleaned_on\": null,\n    \"last_repaired_on\": null,\n    \"needs_repair\": null,\n    \"condition_level\": \"good\",\n    \"condition_issues\": [],\n    \"fit_notes\": \"Light relaxed fit.\",\n    \"alteration_notes\": null,\n    \"notes\": \"Breathable long-sleeve shirt.\",\n    \"summary\": \"The image appears to show a white linen shirt.\",\n    \"warnings\": []\n  }\n}\n```"
}
```

Response: `200 OK`

```json
{
  "suggestion": {
    "name": "White Linen Shirt",
    "category": "Tops",
    "subcategory": null,
    "brand": null,
    "size": null,
    "color_primary": "White",
    "color_secondary": null,
    "material": "Linen",
    "season": "Summer",
    "usage_contexts": ["summer", "resort"],
    "formality": null,
    "status": null,
    "lifecycle_state": null,
    "remembered_last_used": null,
    "recorded_use_dates": [],
    "production_date": null,
    "acquired_on": null,
    "purchase_price": null,
    "acquisition_source": null,
    "provenance_type": null,
    "care_instructions": null,
    "last_cleaned_on": null,
    "last_repaired_on": null,
    "needs_repair": null,
    "condition_level": "good",
    "condition_issues": [],
    "fit_notes": "Light relaxed fit.",
    "alteration_notes": null,
    "notes": "Breathable long-sleeve shirt.",
    "summary": "The image appears to show a white linen shirt.",
    "warnings": []
  }
}
```

`POST /api/v1/items/:id/move`

Request:

```json
{
  "to_location_id": "location-1779735257711-0",
  "reason": "packing"
}
```

Response: `200 OK`

```json
{
  "id": "movement-1779735267045-0",
  "item_id": "item-1779735257714-1",
  "from_location_id": null,
  "to_location_id": "location-1779735257711-0",
  "reason": "packing",
  "notes": null,
  "moved_at": "2026-05-25 18:54:27"
}
```

`GET /api/v1/items/:id/movements`

```json
{
  "movements": [
    {
      "id": "movement-1779735267045-0",
      "item_id": "item-1779735257714-1",
      "from_location_id": null,
      "to_location_id": "location-1779735257711-0",
      "reason": "packing",
      "notes": null,
      "moved_at": "2026-05-25 18:54:27"
    }
  ]
}
```

`PATCH /api/v1/trips/:id`

Request:

```json
{
  "luggage_type": "carry-on",
  "notes": "Two nights"
}
```

Response: `200 OK`

```json
{
  "id": "trip-1779735257716-2",
  "name": "Berlin Weekend",
  "destination": "Berlin",
  "start_date": null,
  "end_date": null,
  "trip_type": null,
  "luggage_type": "carry-on",
  "notes": "Two nights",
  "created_at": "2026-05-25 18:54:17",
  "updated_at": "2026-05-25 19:30:00"
}
```

`GET /api/v1/trips/:id/items`

```json
{
  "trip_items": [
    {
      "id": "trip-item-1779735267049-1",
      "trip_id": "trip-1779735257716-2",
      "item_id": "item-1779735257714-1",
      "item_name": "Travel Coat",
      "planned_day": "day-1",
      "status": "packed",
      "notes": "Packed in top section"
    }
  ]
}
```

`POST /api/v1/tags`

Request:

```json
{
  "tag_type": "nfc",
  "external_identifier": "04-A2-88-FF",
  "label": "Overshirt NFC",
  "bound_entity_type": "item",
  "bound_entity_id": "item-1779738000000-0"
}
```

`PATCH /api/v1/tags/:id`

Request:

```json
{
  "label": "Travel Coat NFC",
  "bound_entity_type": "item",
  "bound_entity_id": "item-1779738000000-0",
  "notes": "Moved to garment tag"
}
```

Response: `200 OK`

```json
{
  "id": "tag-1779739000000-0",
  "tag_type": "nfc",
  "external_identifier": "04-A2-88-FF",
  "label": "Travel Coat NFC",
  "bound_entity_type": "item",
  "bound_entity_id": "item-1779738000000-0",
  "notes": "Moved to garment tag",
  "created_at": "2026-05-26 10:00:00",
  "updated_at": "2026-05-26 10:05:00"
}
```

`DELETE /api/v1/tags/:id`

Response: `204 No Content`

`POST /api/v1/pairing-approvals`

Request:

```json
{
  "requested_device_name": "iPhone"
}
```

Response: `201 Created`

```json
{
  "id": "pairing-1779800000000-0",
  "pairing_code": "A1B2C3D4E5F6",
  "requested_device_name": "iPhone",
  "status": "pending",
  "expires_at": "2026-05-26 15:10:00",
  "consumed_at": null,
  "created_at": "2026-05-26 15:00:00"
}
```

`POST /api/v1/pairing/complete`

Request:

```json
{
  "pairing_code": "A1B2C3D4E5F6",
  "display_name": "Andrea iPhone"
}
```

Response: `201 Created`

```json
{
  "device": {
    "id": "device-1779800005000-1",
    "display_name": "Andrea iPhone",
    "certificate_pem": "-----BEGIN CERTIFICATE-----\n...",
    "certificate_fingerprint_sha256": "abc123...",
    "status": "active",
    "paired_at": "2026-05-26 15:00:05",
    "last_seen_at": null,
    "revoked_at": null,
    "notes": null
  },
  "certificate_pem": "-----BEGIN CERTIFICATE-----\n...",
  "private_key_pem": "-----BEGIN PRIVATE KEY-----\n...",
  "ca_certificate_pem": "-----BEGIN CERTIFICATE-----\n..."
}
```

Pairing approvals expire after ten minutes. The operator receives the 12-character code at issuance. Listing approvals omits it. The enrollment response contains the device private key once and carries `Cache-Control: no-store`. Invalid, expired and used codes return `401 PAIRING_INVALID`. A peer can make up to five failed attempts in ten minutes. The global limit is 30 failures in the same interval. A response of `429 RATE_LIMITED` includes the remaining delay in seconds in `Retry-After`.

For `POST /api/v1/device-sessions/challenge`, send `{"device_id":"device-example"}`. The server returns a one-time hex challenge and `"expires_in_seconds":60`. Signing and proof formats are in the [v1 session contract](V1_CONTRACT.md#trust-and-sessions). The challenge budget allows five requests per peer and 30 globally in ten minutes, shared between both listeners. Proof failures use the same limits with a separate budget.

`POST /api/v1/device-sessions/open` accepts the device ID, challenge, DER-encoded ECDSA signature as hex, `transport_kind`, and optional `transport_address`. Use `http` for local loopback or `https` for the external listener. Success returns HTTP 201 with `session` and `session_token`. The serialized bearer appears only in this response. The retired certificate-only request returns `401 REPAIR_REQUIRED`.

Send `{}` with the lease bearer to `POST /api/v1/device-sessions/:id/heartbeat`. The response contains the refreshed session. Send `{"reason":"finished"}` with the same bearer to `POST /api/v1/device-sessions/:id/close` and expect 204. A valid bearer used with another lease's ID receives `403 FORBIDDEN`.

With the local operator cookie, `DELETE /api/v1/trusted-devices/:id` revokes the device and invalidates its active lease. Successful revocation returns 204. Enrollment records created before the proof migration remain visible for the operator. They require re-pairing before the device can obtain a new lease.

## Error contract

API handler errors use a shared envelope. Match `error.request_id` to the `X-Request-ID` response header.

```json
{
  "error": {
    "code": "ITEM_NOT_FOUND",
    "message": "Item not found",
    "details": {
      "item_id": "does-not-exist"
    },
    "request_id": "http-1764172000990-9"
  }
}
```

Current error codes include:

- `INVALID_REQUEST`
- `USE_MOVE_ENDPOINT`
- `INVALID_MULTIPART`
- `INVALID_FILE_COUNT`
- `MEDIA_TOO_LARGE`
- `UNSUPPORTED_MEDIA_TYPE`
- `ITEM_NOT_FOUND`
- `ITEM_MEDIA_NOT_FOUND`
- `LOCATION_NOT_FOUND`
- `TRIP_NOT_FOUND`
- `TRIP_ITEM_NOT_FOUND`
- `TAG_NOT_FOUND`
- `CONFLICT`
- `INTERNAL_ERROR`

See the [session contract](V1_CONTRACT.md#trust-and-sessions) for authentication errors and the [media section](#media-upload-and-download) for analysis errors. `SERVICE_NOT_READY` is the initialization-error mapping. CLI startup and `doctor` diagnose initialization failures before the listener can start.

## Referenced records

When creating a garment or a sublocation, moving a garment, adding a trip entry, or binding a tag, use an ID returned by the matching list or create operation. An invalid ID value returns 400 with `INVALID_REQUEST` and the input field name. An unknown reference returns 404 with the resource's not-found code. A known record of the wrong kind or an already registered tag identity returns 409 with `CONFLICT`. A failed write does not create a partial record.

## Filtering behavior

Filtering is now available on `GET /api/v1/items` with these query parameters:

- `q`
- `category`
- `brand`
- `season`
- `current_location_id`
- `status`

Example:

```text
/api/v1/items?brand=Example&season=Summer&status=ready
```

## Media upload and download

Send one to eight `file` parts to `POST /api/v1/items/:id/media`. One optional UTF-8 `caption` applies to every file, in any part order. A successful response contains all the created records. Rejected or interrupted uploads leave the item unchanged.

| Accepted content | Maximum per file |
|---|---|
| JPEG, PNG, HEIC, HEIF | 20 MiB |
| MP4, QuickTime MOV | 128 MiB |

A request can carry 256 MiB of file bytes and a 257 MiB multipart body. One MiB is 1,048,576 bytes. The backend checks the content and any explicit MIME declaration. For a missing or generic `application/octet-stream` declaration, the file contents determine the type. The original filename is display metadata. [Media contract](V1_CONTRACT.md#media)

To read a file, use its `relative_file_path` at the server origin with the same authorized session. The response streams verified content inline, with `nosniff` and a sandboxed content security policy. A video request with one satisfiable byte range returns HTTP 206. An invalid, multiple or unsatisfiable range returns HTTP 416 and the file size in `Content-Range`. An unsupported legacy file returns HTTP 415.

For backend photo analysis, send one JPEG or PNG of up to 20 MiB to `POST /api/v1/items/analyze-photo`. The multipart body may include up to 1 MiB of overhead. The backend validates the photo before invoking the configured local Codex command and returns suggested item fields.

Each backend process accepts two simultaneous analysis requests. An additional request receives HTTP 429 with `ANALYSIS_BUSY`. The HTTP upload has 60 seconds to arrive. Once the photo is ready, the external command has a separate 60-second deadline and its JSON reply is limited to 128 KiB. HTTP 504 (`ANALYSIS_TIMEOUT`) signals an exceeded deadline, 503 (`ANALYSIS_UNAVAILABLE`) identifies an unavailable analyzer, and 502 (`ANALYSIS_FAILED`) identifies an unsuccessful run or unreadable reply. Clients can still submit a personal ChatGPT suggestion through `POST /api/v1/items/import-suggestion`. [Analysis setup and permissions](CODEX_SETUP.md#photo-analysis-runtime)


`GET /api/v1/items/suggestion-bootstrap` returns the backend-owned reusable prompt for a personal ChatGPT session.

`POST /api/v1/items/import-suggestion` accepts:

- `application/json`
- one `content` field containing the pasted ChatGPT response

Canonical external response rules:

- envelope format must be `MWH_ITEM_SUGGESTION_V1`
- the envelope must include a `suggestion` object
- the suggestion object must use the same field names as the backend photo-analysis response
- unknown values should be `null`, not empty strings
- `summary` must be a non-empty string
- `warnings` must be an array of strings

Backend behavior for pasted suggestions:

- accepts either a raw JSON body or the first fenced ```json block in a pasted chat response
- tolerates harmless surrounding prose when a fenced JSON block is present
- normalizes common paste artifacts such as smart double quotes and zero-width spacing before strict JSON parsing
- validates the exact envelope shape
- normalizes whitespace through the same suggestion model used by the Codex-backed flow
- rejects malformed or non-conforming payloads with the standard JSON error envelope

The manual ChatGPT import path does not require the backend machine to run the local `codex` CLI.

User-facing import path:

1. copy the reusable bootstrap prompt from the browser item form, Apple create-item flow, or `GET /api/v1/items/suggestion-bootstrap`
2. paste it once into a personal ChatGPT chat
3. upload one item photo there
4. paste the returned `MWH_ITEM_SUGGESTION_V1` JSON into MyWardrobeHelper
5. let the backend import and prefill the item form before saving

When to choose which suggestion path:

- choose `POST /api/v1/items/analyze-photo` when the backend machine has a working local `codex` CLI login and you want the most direct integrated flow
- choose `GET /api/v1/items/suggestion-bootstrap` plus `POST /api/v1/items/import-suggestion` when you want to use a personal ChatGPT account instead of backend-side Codex quota

## Extended item metadata

Item create, get, patch, list, web forms, MCP item payloads, exports, and the iOS client now share these additional item fields:

- `usage_contexts`
- `lifecycle_state`
- `remembered_last_used`
- `recorded_use_dates`
- `last_used_on`
- `wear_count`
- `production_date`
- `acquired_on`
- `purchase_price`
- `cost_per_wear`
- `acquisition_source`
- `provenance_type`
- `care_instructions`
- `last_cleaned_on`
- `last_repaired_on`
- `needs_repair`
- `condition_level`
- `condition_issues`
- `fit_notes`
- `alteration_notes`

Behavior notes:

- `usage_contexts` is the richer multi-value successor to the older single `season` field; `season` is still populated for compatibility from the first seasonal context when available.
- `recorded_use_dates` stores exact `YYYY-MM-DD` dates and the backend derives `last_used_on` and `wear_count`.
- `cost_per_wear` is backend-derived when both `purchase_price` and at least one recorded use date are available.
- `production_date` accepts either `YYYY` or `YYYY-MM-DD`.
- `acquired_on`, `last_cleaned_on`, and `last_repaired_on` use `YYYY-MM-DD`.
- `lifecycle_state` currently normalizes to `active`, `archive`, `for-sale`, `donate`, `repair`, or `lent-out`.
- `provenance_type` currently normalizes to `bought-new`, `second-hand`, `gifted`, `handmade`, or `other`.
- `condition_level` currently normalizes to `excellent`, `good`, `fair`, or `poor`.

Current limitations:

- width, height, and duration metadata are not extracted yet
- no thumbnail generation yet

## OpenAPI

The hand-authored OpenAPI document for the current API surface lives at [openapi/openapi.json](../openapi/openapi.json).
