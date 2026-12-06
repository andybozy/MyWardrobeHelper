# MyWardrobeHelper

MyWardrobeHelper is a local-first wardrobe management system for one user. A single Rust backend binary owns persistence and business rules, serves a local browser UI, exposes a stable JSON API under `/api/v1`, embeds an MCP server for Codex, and supports native iPhone, iPad, and Mac companion apps over a trusted local connection. The Apple clients share one SwiftUI target. Their supported workflows and platform boundaries are documented in [iOS](docs/IOS.md) and [macOS](docs/MACOS.md).

For item-photo suggestions, the project intentionally supports two operator paths:

- backend-side Codex analysis for an integrated local workflow
- personal ChatGPT bootstrap-and-paste import for quota-sensitive manual operation

Both paths converge back through the Rust backend before the item is saved.

The default server listens on loopback. Sign in to the local browser using a single-use credential from `mywardrobehelper operator login`. Pairing and session behavior are documented in [docs/CONNECTIONS.md](docs/CONNECTIONS.md). See [private local storage](docs/STORAGE.md) for permissions, log retention and legacy CA upgrades.

Start the server and open the local URL it prints. In a second terminal, set `wardrobe_data` to the backend data directory and issue the browser login credential.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator login
```

The credential is valid for one login within ten minutes. Issuing another immediately invalidates the first.

For a physical iPhone or iPad, start the device HTTPS listener and obtain the CA fingerprint locally. Set `wardrobe_tls_name` to the LAN address or DNS name the device will use.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" --lan --tls-name "$wardrobe_tls_name" run
```

In a second terminal:

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator trust
```

Enter the printed CA fingerprint and the backend's HTTPS URL in the app. For example, use `https://wardrobe.local:8789` when the certificate covers that name. Save the profile, then enter the code issued from **Pair a device** in the local browser. By default the operator browser stays on `http://127.0.0.1:8787`, the local MCP bridge on Unix uses port 8788, and the device HTTPS API uses port 8789. With a custom `--port`, these are the base port, base + 1 and base + 2. `operator ca` writes the public CA certificate in DER format to standard output. The private issuing key stays in the server's data directory.

When upgrading an existing data directory, review its ownership and saved CA files. On Unix, the managed permission repair handles both legacy CA files and active CA generations. [Storage permission repair](docs/STORAGE.md)

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" doctor --fix-permissions
```

The first successful upgrade records the SHA-256 fingerprint of the CA in SQLite. An interruption during the approval migration preserves the pre-upgrade rows. Old pairing codes expire on upgrade, including unused codes. A missing or replaced pinned CA requires the original matching certificate and key from the operator's backup.

## Architecture direction

Four first-class surfaces share the same backend service layer:

- Local browser UI rendered by the Rust backend
- Versioned JSON API under `/api/v1`
- Embedded MCP server exposed by `mywardrobehelper mcp serve`
- Native SwiftUI iOS and macOS companion apps that consume the JSON API

Constraints for this repository:

- One Rust backend binary
- SQLite for structured data
- Filesystem media storage outside the binary
- Server-rendered HTML only
- No cloud-first or multi-service architecture
- No React/Node/Electron stack

## Current status

The 29 P0/P1 tasks are complete. The backlog records their verification evidence and the 11 deferred P2 enhancements. [Project status](TASKS.md)

- The Rust backend manages the private data directory, SQLite migrations and wardrobe records for items, media, locations, movements, trips and physical tags.
- The browser dashboard and status page show wardrobe counts. Failed forms show corrective guidance and a request ID that the operator can match to the local log.
- A versioned JSON API foundation now ships under `/api/v1`
- An embedded STDIO MCP server now ships for live wardrobe tool use
- Item create/view/edit/delete flows and filesystem-backed media upload/deletion now work through the backend
- Hierarchical locations and movement history now work through the backend, web UI, API, and MCP
- Trip creation and editing and packing-list status flows use the same backend across the web UI, API and MCP
- The iOS/iPadOS and macOS companions share a SwiftUI target. iOS supports connection setup, trusted pairing, item browsing and editing, media, photo suggestions and manual tag lookup; the Mac provides the documented native subset. Locations and trips remain in the web UI, live scanning is not implemented, and there is no Bonjour discovery or offline wardrobe store. [Apple support matrix](docs/MACOS.md)
- Apple clients upload one to eight verified photos or videos in a single batch. The browser streams saved videos and supports seeking. [Media formats and limits](docs/API.md#media-upload-and-download)
- Physical tag registration and resolution groundwork exists in the backend and API; native clients support manual lookup only.
- Shared item filtering and dashboard summaries now work across the backend, web UI, API, and MCP
- SQLite backups support database recovery. JSON exports provide structured records and media metadata
- A single `cargo run --locked --release` startup path now initializes missing local state, serves the browser and API on loopback, and exposes the authenticated local MCP listener on Unix
- Codex-bin photo analysis can now suggest item fields through the backend, web item form, JSON API, Apple create flow, and MCP
- A personal ChatGPT bootstrap-and-paste path now lets users prefill item fields through the same backend suggestion model without spending backend-side Codex quota
- Items now support richer lifecycle, acquisition, care, condition, fit, and usage-context metadata with backend-derived wear metrics
- Apple companions can pair as trusted devices, store scoped certificate bundles in Keychain, and maintain reconnecting sessions. The Mac workflows and differences are documented in [docs/MACOS.md](docs/MACOS.md).
- Structured operational logs and a separate audit trail now persist under `.data/logs/` with CLI- and env-configurable verbosity

## Repository layout

```text
src/                  Rust backend, CLI, services, repositories and transports
docs/                 API, MCP, Codex, iOS, macOS, and release documentation
ios/                  Shared native iOS/iPadOS and macOS companion app project
assets/               Static assets for the server-rendered UI
templates/            HTML templates
migrations/           SQLite migrations
openapi/              Versioned OpenAPI description for /api/v1
scripts/              Local verification, CI and Apple release checks
tests/                Backend integration and smoke tests
```

## Guide

For the GitHub-facing documentation hub covering the backend, web app, iOS and macOS companions, API, MCP, commands, storage, and verification workflow, start with [docs/](docs/).

## Runtime commands

Run the backend binary with:

- `cargo run --locked --release`
- `cargo run --locked -- help`
- `cargo run --locked -- init`
- `cargo run --locked -- doctor`
- `cargo run --locked -- serve`
- `cargo run --locked -- backup`
- `cargo run --locked -- export`
- `cargo run --locked -- logs recent`
- `cargo run --locked -- mcp serve`
- `cargo run --locked -- mcp connect`

## Operator workflow

For live wardrobe state and actions:

- start the backend with `cargo run --release`
- configure [the appropriate MCP command](docs/MCP.md#recommended-local-workflow) for Codex
- use the backend as the source of truth for reads and writes

For item-photo field suggestions:

- choose backend-side Codex when you want the fewest manual steps
- choose the personal ChatGPT path when you want to conserve backend-side Codex quota
- in both cases, let MyWardrobeHelper validate and normalize the suggestion before saving the item

Current command behavior:

- running with no command starts the full local stack, initializes the configured data directory if needed, binds browser/API HTTP to loopback, and starts the MCP listener on Unix at `127.0.0.1` on the HTTP base port plus one. `--lan` enables companion HTTPS on the base port plus two. Operator HTTP and MCP stay on loopback
- `init` creates the external data directory layout, creates `wardrobe.sqlite3`, and runs SQLite migrations
- `run`, `serve`, `mcp serve`, and export-backed flows automatically apply pending migrations on an existing initialized data directory
- `doctor` checks the resolved config, filesystem layout, writability, and database schema health
- `serve` starts the local HTTP server, serves the browser UI and `/api/v1`, and prints the operator URL
- `backup` writes an integrity-checked SQLite snapshot to `backups/`, including committed writes in the WAL
- `export` writes a structured JSON snapshot of items, media metadata, locations, movements, trips, trip items, and physical tags
- `mcp serve` starts the embedded MCP server over STDIO
- `mcp connect` bridges STDIO to the local MCP listener on Unix
- `logs recent` prints the latest warn/error or failed request/tool records from the local operations log
- `--log-level error|warn|info|debug` changes the operational logging verbosity for any command

## Configuration

Defaults:

- host: `127.0.0.1`
- port: `8787`
- data directory: `.data`

Overrides:

- `--host HOST`
- `--port PORT`
- `--data-dir PATH`
- `--lan` enables the companion HTTPS listener on base port + 2 without exposing operator HTTP; provide `--tls-name NAME` or `MYWARDROBEHELPER_TLS_NAME` for the reachable certificate identity. A physical iPhone/iPad uses this verified HTTPS endpoint, not the loopback browser URL.
- `--log-level LEVEL`
- `MYWARDROBEHELPER_HOST`
- `MYWARDROBEHELPER_PORT`
- `MYWARDROBEHELPER_DATA_DIR`
- `MYWARDROBEHELPER_LOG_LEVEL`

## Data directory layout

The backend keeps mutable state outside the binary:

```text
.data/
  wardrobe.sqlite3
  media/
    items/
  backups/
  exports/
  logs/
  codex/
```

The `codex/` directory is created on demand as a local scratch workspace for structured photo-analysis runs.

SQLite migrations live in `migrations/` and are applied during `init`. The current initial schema creates:

- `locations`
- `items`
- `item_media`
- `movements`
- `trips`
- `trip_items`
- `physical_tags`

## Durability and recovery

- `cargo run --locked -- backup` writes a standalone, timestamped SQLite snapshot under `backups/` while the server is running
- `cargo run --locked -- export` reads one consistent database snapshot and writes structured JSON under `exports/`
- current JSON exports include media metadata but not the media file bytes themselves
- media files live under `media/items/`. Keep a separate copy of the media and certificate directories for local recovery. [Backup contents and recovery](docs/BACKUP.md)
- starting the server reconciles interrupted uploads and retries queued media deletions while preserving files still used by a wardrobe record. [Media recovery](docs/STORAGE.md#interrupted-media-operations)
- operational logs and audit logs stay on disk under `logs/`; see [docs/LOGGING.md](docs/LOGGING.md)

## Checks

Run the local CI commands to check dependencies and their licenses, scan Git history, produce Rust coverage and exercise the native clients. The workflow also runs the process-tree test on Windows. [CI commands and update policy](docs/CI.md)

Use Rust 1.95.0 with Clippy and rustfmt. Rustup selects the repository toolchain automatically. Run the following from the repository root.

```bash
rustup show active-toolchain
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo build --locked --release --all-features
```

For Apple builds and tests, use the discovered Xcode destinations and unsigned simulator/device builds. `scripts/verify_local.sh` runs the local Rust, throwaway-data, iOS, macOS, and iOS UI gates; see [verification instructions](docs/VERIFY_LOCAL.md) and the [iOS](docs/IOS.md) and [macOS](docs/MACOS.md) support guides.

On a Mac with Xcode, `scripts/verify_apple_release.sh` checks app identity, icons, privacy manifest, local networking and sandbox entitlements in temporary iOS and macOS products. It does not distribute or upload them. [Apple build and release checks](docs/APPLE_RELEASE.md)

## Workflow

- `TODO.md` contains unfinished top-level sections only.
- `IMPLEMENTED.md` records completed sections in chronological order.
- One completed top-level section maps to one git commit.
- Public behavior is not complete until code, docs, and verification are all updated together.

See `AGENTS.md` for repository rules and `docs/CODEX_SETUP.md` for Codex integration guidance.
