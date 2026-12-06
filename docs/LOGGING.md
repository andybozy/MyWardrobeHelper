# Logging and Diagnostics

## What exists now

MyWardrobeHelper now writes two local JSONL log streams under the configured data directory:

- `logs/operations.log`
- `logs/audit.log`

They live under the same external data root as the SQLite database, media, backups, and exports. With the default layout that means:

```text
.data/
  logs/
    operations.log
    audit.log
```

Rotated files are kept beside the current files as:

- `operations.log.1`
- `operations.log.2`
- `operations.log.3`
- `audit.log.1`
- `audit.log.2`
- `audit.log.3`

The first implementation rotates when a current log file reaches roughly 5 MB.

## Operational vs audit logs

`operations.log` is for runtime diagnostics:

- CLI startup and resolved config
- SQLite migration activity
- HTTP and JSON API requests with request IDs, status, and duration
- MCP requests and tool calls with request IDs, tool names, success/failure, and duration
- filesystem media reads and writes
- backup and export activity

`audit.log` is for important user-visible state changes:

- item create, update, move
- item media attach
- location create
- trip create, update, trip-item add, update, delete
- physical tag create, update, delete, resolve
- trusted-device pairing approvals, pairing completion, session open, heartbeat, and close

Audit records also include the current backend surface when available:

- `web`
- `api`
- `mcp`
- `system`

## Log format

The logs are newline-delimited JSON for straightforward `grep`, `jq`, or text-editor inspection.

Representative operation record:

```json
{"timestamp_unix_ms":1764172000123,"stream":"operations","surface":"api","level":"info","target":"http.request","message":"HTTP request completed","request_id":"http-1764172000123-8","method":"GET","path":"/api/v1/items","status":200,"duration_ms":14}
```

Representative failed API request record:

```json
{"timestamp_unix_ms":1764172000999,"stream":"operations","surface":"api","level":"warn","target":"http.request","message":"HTTP request completed","request_id":"http-1764172000990-9","method":"POST","path":"/api/v1/items/analyze-photo","status":400,"duration_ms":3,"error_code":"INVALID_FILE_COUNT"}
```

Representative audit record:

```json
{"timestamp_unix_ms":1764172000456,"stream":"audit","surface":"mcp","event":"trip_item.add","trip_id":"trip-1764172000000-0","trip_item_id":"trip-item-1764172000450-0","item_id":"item-1764171000000-1","status":"planned"}
```

## Verbosity control

Use either the CLI flag or the environment variable:

```bash
cargo run -- --log-level debug doctor
```

```bash
MYWARDROBEHELPER_LOG_LEVEL=warn cargo run --release
```

Supported levels:

- `error`
- `warn`
- `info`
- `debug`

The default is `info`.

Audit logging is always written regardless of the operational log level.

## Sensitive value handling

Persistent logs redact keys such as:

- `private_key_pem`
- `session_token`
- `certificate_pem`
- `ca_certificate_pem`
- `pairing_code`

The service and MCP logging paths also avoid writing large certificate or token payloads when the summary metadata is enough.

## Request correlation

HTTP and API request logs include a generated request ID. The backend also returns that ID in the `x-request-id` response header for HTTP responses.

HTML error pages and JSON error envelopes show the request ID. Use it to find the matched route, HTTP status, machine error code and, for an unexpected failure, a diagnostic category in the private `sanitized_cause` field. The browser’s System Status page shows database availability and record counts. Run `mywardrobehelper doctor` or `mywardrobehelper logs recent` on the backend computer for operational details.

MCP request logs include a request identifier derived from the incoming JSON-RPC `id` when possible.

## How to inspect failures

Common local workflows:

```bash
tail -n 50 .data/logs/operations.log
```

```bash
tail -n 50 .data/logs/audit.log
```

```bash
rg "mcp.tool|http.request|db.migrate" .data/logs/operations.log
```

```bash
rg "item.move|pairing.complete|session.open" .data/logs/audit.log
```

```bash
cargo run -- logs recent
```

```bash
rg 'http-1764172000990-9' .data/logs/operations.log
```

```bash
rg 'mcp.tool|wardrobe.delete_item' .data/logs/operations.log
```

Common local problems to inspect this way:

- bad multipart uploads for `/api/v1/items/analyze-photo` or item-media upload
- local Codex photo-analysis readiness or request failures
- trusted-device session heartbeat failures
- missing item or item-media deletes
- MCP tool failures tied to a specific tool name

## Doctor and status surfaces

`cargo run -- doctor` now reports:

- the operations log path
- the audit log path
- the active log level
- whether the logs directory is writable

The browser `System Status` page surfaces the same doctor output.

It now also shows a recent-issues table sourced from the same local operations log summary used by `cargo run -- logs recent`.
