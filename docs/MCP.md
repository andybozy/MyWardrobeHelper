# MCP

## Why MCP exists here

MyWardrobeHelper exposes an embedded MCP server so Codex can use real local wardrobe state and actions through the same backend service layer used by the browser UI and JSON API.

This avoids browser scraping and keeps the Rust backend as the source of truth.

## Transport

Command:

- `cargo run --release`
- `cargo run -- mcp serve`
- `cargo run -- mcp connect`

Current transport:

- shared local TCP listener on `127.0.0.1:<http-port + 1>` when the default full-stack runtime is active
- STDIO for the standalone `mcp serve` command
- newline-delimited JSON-RPC messages
- no HTTP MCP transport yet

The server supports initialization, `tools/list`, `tools/call`, and `ping`.

Shared create and update tools publish the property types from the [v1 OpenAPI document](../openapi/openapi.json), plus the resource IDs supplied by an MCP caller. A tool failure returns a machine code, message, optional details and a request ID in `structuredContent.error`. Protocol errors use JSON-RPC error responses. Run `cargo test --locked --all-features contract_` to check the advertised tools and the HTTP/Apple contract fixtures.

Operational note:

- MCP requests and tool calls are now logged to `.data/logs/operations.log`
- state-changing MCP tool calls also emit audit records to `.data/logs/audit.log`

## Recommended local workflow

1. Run `cargo run --release`.
2. Configure Codex to run `cargo run --quiet --release -- mcp connect --data-dir .data`.
3. Pass the server's `--port` to `mcp connect` if you changed it from the default.

`mcp connect` uses STDIO with Codex and authenticates to the running backend on loopback before forwarding JSON-RPC. Run both commands as the local operator and point them at the same data directory. On Unix, `run` creates `mcp-bridge/` with mode `0700` and an owner-only credential with mode `0600`. Keep that directory private. A missing credential means the corresponding backend has yet to initialize its bridge. On other platforms, `run` starts the HTTP server and prints a message directing the operator to `mywardrobehelper mcp serve` over STDIO. Use the same data directory with this command.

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
