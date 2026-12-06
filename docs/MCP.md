# MCP

## Why MCP exists here

MyWardrobeHelper exposes an embedded MCP server so Codex can use real local wardrobe state and actions through the same backend service layer used by the browser UI and JSON API.

This avoids browser scraping and keeps the Rust backend as the source of truth.

## Transport

On Unix, `run` starts the authenticated MCP bridge on IPv4 loopback at the HTTP base port plus one. The default bridge address is `127.0.0.1:8788`. All platforms support standalone STDIO through `mcp serve`. Both transports use newline-delimited JSON-RPC.

The server supports initialization, `tools/list`, `tools/call`, and `ping`.

Shared create and update tools publish the property types from the [v1 OpenAPI document](../openapi/openapi.json), plus the resource IDs supplied by an MCP caller. A tool failure returns a machine code, message, optional details and a request ID in `structuredContent.error`. Protocol errors use JSON-RPC error responses. Run `cargo test --locked --all-features contract_` to check the advertised tools and the HTTP/Apple contract fixtures.

Operational note:

- MCP requests and tool calls are now logged to `.data/logs/operations.log`
- state-changing MCP tool calls also emit audit records to `.data/logs/audit.log`

## Recommended local workflow

Set `wardrobe_data` to the backend data directory and `wardrobe_http_port` to the HTTP base port. With the default configuration from the repository root, use `.data` and `8787`. On Unix, start the backend in one terminal.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" --port "$wardrobe_http_port" run
```

With the backend running, use the same directory and base port in a second terminal or configure Codex to launch the bridge. [Codex configuration](CODEX_SETUP.md#project-local-codex-config)

```bash
cargo run --locked --quiet --release -- --data-dir "$wardrobe_data" --port "$wardrobe_http_port" mcp connect
```

`mcp connect` uses STDIO with Codex and authenticates to the backend before forwarding requests. Run both processes as the local operator. The backend creates `mcp-bridge/` under the data directory with mode `0700` and its `mcp-bridge/credential` with mode `0600`. Both paths must belong to the operator. If the credential is missing, verify that `run` started successfully and that both processes use the same directory. [Storage diagnostics](STORAGE.md)

When the client closes its input, the connector forwards any pending server replies before it exits. Stopping the backend also closes the connector, even if the client keeps its input open.

On other platforms, use `run` for the HTTP server and configure Codex to launch the standalone command with the same data directory.

```bash
cargo run --locked --quiet --release -- --data-dir "$wardrobe_data" mcp serve
```

## Current tool surface

Implemented tools:

- `wardrobe.health`
- `wardrobe.list_items`
- `wardrobe.get_item`
- `wardrobe.create_item`
- `wardrobe.update_item`
- `wardrobe.delete_item`
- `wardrobe.analyze_item_photo`
- `wardrobe.list_locations`
- `wardrobe.create_location`
- `wardrobe.move_item`
- `wardrobe.delete_item_media`
- `wardrobe.get_item_movements`
- `wardrobe.list_trips`
- `wardrobe.create_trip`
- `wardrobe.update_trip`
- `wardrobe.get_trip`
- `wardrobe.add_trip_item`
- `wardrobe.update_trip_item`
- `wardrobe.list_trip_items`
- `wardrobe.remove_trip_item`
- `wardrobe.list_tags`
- `wardrobe.get_tag`
- `wardrobe.register_physical_tag`
- `wardrobe.resolve_physical_tag`
- `wardrobe.update_physical_tag`
- `wardrobe.delete_physical_tag`

Required acceptance tools present for this section:

- `wardrobe.health`
- `wardrobe.list_items`
- `wardrobe.get_item`
- `wardrobe.list_locations`
- `wardrobe.move_item`
- `wardrobe.list_trips`
- `wardrobe.list_trip_items`

## Tool behavior

Design rules followed here:

- stable tool names
- shared backend service-layer calls only
- deterministic JSON outputs
- explicit JSON schemas in `tools/list`
- tool execution failures reported as MCP tool results with `isError: true`

Tool output shape:

- `content`: text block with a JSON summary
- `structuredContent`: machine-readable JSON object
- `isError: true` for tool-level failures such as invalid arguments or missing entities

Current filtering support:

- `wardrobe.list_items` accepts optional `q`, `category`, `brand`, `season`, `current_location_id`, and `status` arguments
- `wardrobe.analyze_item_photo` accepts a local `image_path` for one JPEG or PNG of up to 20 MiB. The server verifies the content before sending its private copy to Codex and returns structured item-field suggestions
- `wardrobe.create_item` and `wardrobe.update_item` now accept the richer lifecycle, acquisition, care, condition, fit, and usage-context metadata supported by the shared item model
- `wardrobe.delete_item` and `wardrobe.delete_item_media` now expose destructive cleanup flows through the same backend service layer used by the browser UI and JSON API
- `wardrobe.list_tags`, `wardrobe.get_tag`, `wardrobe.register_physical_tag`, and `wardrobe.resolve_physical_tag` expose live physical-tag operations through the same backend service layer used by the JSON API
- `wardrobe.update_physical_tag` and `wardrobe.delete_physical_tag` now complete the physical-tag lifecycle through the same backend service layer

The item, trip, packing-entry and physical-tag update tools change only supplied arguments. Send JSON `null` to clear an optional value or `[]` to empty a list. A packing-entry update with only `notes` preserves its planned day and status. An empty update preserves the record. [Field rules](V1_CONTRACT.md#patch-validation-and-compatibility)

Use the structured error on a failed relationship change. `ITEM_NOT_FOUND` and `LOCATION_NOT_FOUND` identify a missing target. `CONFLICT` reports an incompatible record or an existing tag identity.

Pass the owning trip ID to `wardrobe.update_trip_item` and `wardrobe.remove_trip_item`. A successful removal returns `removed: true`. Repeating it, or using the ID of another existing trip, returns `TRIP_ITEM_NOT_FOUND`. An unknown trip returns `TRIP_NOT_FOUND`.

Item and trip tools validate calendar dates through the backend. A date error reports `INVALID_REQUEST` and a field name in `structuredContent.error.details.field`. [Accepted dates and trip ranges](API.md#calendar-dates)

`wardrobe.analyze_item_photo` shares its two process slots and 60-second deadline with HTTP analysis. Read the structured error code to decide whether to retry a busy or timed-out request or check the analyzer installation. [Analysis errors and limits](API.md#media-upload-and-download)

## Protocol flow

Typical session:

1. Client sends `initialize`
2. Server responds with negotiated protocol version and tool capability
3. Client sends `notifications/initialized`
4. Client uses `tools/list` and `tools/call`

Supported protocol versions:

- `2025-11-25`
- `2025-06-18`
- `2025-03-26`
- `2024-11-05`

## Examples

Initialize:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"example-client","version":"1.0.0"}}}
```

List tools:

```json
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
```

Call a tool:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"wardrobe.health","arguments":{}}}
```

## Current limitations

- no MCP resources or prompts yet
- no tool-update notifications (`listChanged` is `false`)
- no streamable HTTP transport yet
- photo analysis depends on a working local `codex` CLI login on the backend machine

## Related files

- MCP transport: [src/mcp/mod.rs](../src/mcp/mod.rs)
- Shared service layer: [src/services/mod.rs](../src/services/mod.rs)
- Codex setup: [docs/CODEX_SETUP.md](CODEX_SETUP.md)
