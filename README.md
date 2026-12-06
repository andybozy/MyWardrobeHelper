# MyWardrobeHelper

MyWardrobeHelper is a local-first wardrobe management system for one user. The long-term product is a single Rust backend binary that owns persistence and business rules, serves a local browser UI, exposes a stable JSON API under `/api/v1`, embeds an MCP server for Codex, and supports a native iOS companion app over the local network.

For item-photo suggestions, the project intentionally supports two operator paths:

- backend-side Codex analysis for an integrated local workflow
- personal ChatGPT bootstrap-and-paste import for quota-sensitive manual operation

Both paths converge back through the Rust backend before the item is saved.

The default server listens on loopback. Sign in to the local browser using a single-use credential from `mywardrobehelper operator login`. Pairing and session behavior are documented in [docs/CONNECTIONS.md](docs/CONNECTIONS.md). See [private local storage](docs/STORAGE.md) for permissions, log retention and legacy CA upgrades.

Start the server and open the local URL it prints. In a second terminal, issue the browser login credential using the same data directory:

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator login
```

Set `wardrobe_data` to the directory passed to the running server. The credential is valid for one login within ten minutes. Issuing another immediately invalidates the first.

For a physical iPhone or iPad, start the device HTTPS listener and obtain the CA fingerprint locally. Set `wardrobe_tls_name` to the LAN address or DNS name the device will use.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" --lan --tls-name "$wardrobe_tls_name" run
```

In a second terminal:

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator trust
```

Enter the printed CA fingerprint and `https://<server-name>:8789` in the app, save the profile, then enter the code issued from **Pair a device** in the local browser. By default the operator browser stays on `http://127.0.0.1:8787`, the local MCP bridge uses port 8788, and the HTTPS API uses port 8789. With a custom `--port`, these are the base port, base + 1 and base + 2. `operator ca` writes the public CA certificate in DER format to standard output. The private issuing key stays in the server's data directory.

When upgrading an existing data directory, first verify its ownership and the saved CA files locally. The server requires the certificate directory and private key to be accessible only to their owner. For an existing directory and key that you own, these commands repair their Unix modes:

```bash
chmod 700 "$wardrobe_data/certs"
chmod 600 "$wardrobe_data/certs/ca-key.pem"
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

The repository now has a working local-first stack:

- Rust backend binary project exists and builds
- Project guidance, backlog tracking, and core docs are initialized
- CLI commands exist for `init`, `doctor`, `serve`, `backup`, `export`, and `mcp serve`
- Data directory resolution and layout management are implemented
- SQLite migrations create the initial schema for items, media, locations, movements, trips, trip items, and physical tags
- Shared domain, repository, service, and app-context layers exist for health, item, location, and trip basics
- The browser dashboard and status page show wardrobe counts. Failed forms show corrective guidance and a request ID that the operator can match to the local log.
- A versioned JSON API foundation now ships under `/api/v1`
- An embedded STDIO MCP server now ships for live wardrobe tool use
- Item create/view/edit/delete flows and filesystem-backed media upload/deletion now work through the backend
- Hierarchical locations and movement history now work through the backend, web UI, API, and MCP
- Trip CRUD and packing-list status flows now work through the backend, web UI, API, and MCP
- The native iOS app now stores a backend profile and can test `/api/v1/health` and `/api/v1/server-info`
- The native iOS app can now list backend items, open item detail, create richer item records, and edit existing ones
- The native iOS item forms now show inline red explanations for common validation mistakes before and after backend submission
- The Apple clients upload one to eight verified photos or videos in a single batch. The browser streams saved videos and supports seeking. [Media formats and limits](docs/API.md#media-upload-and-download)
- Physical tag registration and resolution groundwork now exists in the backend and API
- The native iOS app now has a tag tools screen plus a scanner abstraction for future NFC/QR work
- Shared item filtering and dashboard summaries now work across the backend, web UI, API, and MCP
- Backup and structured JSON export now preserve real wardrobe data for recovery workflows
- A single `cargo run --release` startup path now initializes missing local state, serves the browser and API on loopback, and exposes the authenticated local MCP listener
- Codex-bin photo analysis can now suggest item fields through the backend, web item form, JSON API, iOS create flow, and MCP
- A personal ChatGPT bootstrap-and-paste path now lets users prefill item fields through the same backend suggestion model without spending backend-side Codex quota
- Items now support richer lifecycle, acquisition, care, condition, fit, and usage-context metadata with backend-derived wear metrics
- The native iOS companion app now covers connection setup, item browsing, richer item detail, metadata-heavy item creation, media upload/deletion, item deletion, and tag-resolution groundwork
- The native iOS companion app can now pair as a trusted device, store its backend-issued certificate bundle in Keychain, and maintain a reconnecting keepalive session against the backend pairing/session APIs
- Structured operational logs and a separate audit trail now persist under `.data/logs/` with CLI- and env-configurable verbosity

## Repository layout

```text
src/                  Rust backend binary and planned modules
docs/                 API, MCP, Codex, iOS, and tag documentation
ios/                  Native iOS companion app project
assets/               Static assets for the server-rendered UI
templates/            HTML templates
migrations/           SQLite migrations
openapi/              Generated or hand-authored API contract files
tests/                Backend integration and smoke tests
```

## Guide

For the main GitHub-facing documentation hub that covers the backend, web app, iOS app, API, MCP, commands, storage, and verification workflow, start with [docs/](docs/).

## Runtime commands

Run the backend binary with:

- `cargo run --release`
- `cargo run -- help`
- `cargo run -- init`
- `cargo run -- doctor`
- `cargo run -- serve`
- `cargo run -- backup`
- `cargo run -- export`
- `cargo run -- logs recent`
- `cargo run -- mcp serve`
- `cargo run -- mcp connect`

## Operator workflow

For live wardrobe state and actions:

- start the backend with `cargo run --release`
- let Codex attach through the local MCP path
- use the backend as the source of truth for reads and writes

For item-photo field suggestions:

- choose backend-side Codex when you want the fewest manual steps
- choose the personal ChatGPT path when you want to conserve backend-side Codex quota
- in both cases, let MyWardrobeHelper validate and normalize the suggestion before saving the item

Current command behavior:

- running with no command starts the full local stack, auto-initializes the configured data directory if needed, binds HTTP to loopback by default, and starts a local MCP listener for Codex on `127.0.0.1:<http-port + 1>`
- `init` creates the external data directory layout, creates `wardrobe.sqlite3`, and runs SQLite migrations
- `run`, `serve`, `mcp serve`, and export-backed flows automatically apply pending migrations on an existing initialized data directory
- `doctor` checks the resolved config, filesystem layout, writability, and database schema health
- `serve` starts the local HTTP server, serves the browser UI and `/api/v1`, and prints the operator URL
- `backup` writes an integrity-checked SQLite snapshot to `backups/`, including committed writes in the WAL
- `export` writes a structured JSON snapshot of items, media metadata, locations, movements, trips, trip items, and physical tags
- `mcp serve` starts the embedded MCP server over STDIO
- `mcp connect` bridges STDIO to the local MCP listener started by the default `run` mode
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
- `--lan` enables the optional device HTTPS listener. Use `--tls-name` or `MYWARDROBEHELPER_TLS_NAME` for the reachable certificate name or IP.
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

For Apple builds, discover the installed Xcode, Swift compiler and available destinations on the build Mac. Use unsigned generic destinations for compilation and a locally available simulator for tests. The [iOS guide](docs/IOS.md#verification-note) has the commands. Run CLI and HTTP checks with temporary data and a loopback listener as described in the [verification instructions](AGENTS.md#required-baseline-commands).

On a Mac with Xcode, run `scripts/verify_apple_release.sh` to validate the installed app identity, icons, privacy manifest, local networking and sandbox entitlements in the iOS and macOS build products. [Apple build and release checks](docs/APPLE_RELEASE.md)

## Workflow

- `TODO.md` contains unfinished top-level sections only.
- `IMPLEMENTED.md` records completed sections in chronological order.
- One completed top-level section maps to one git commit.
- Public behavior is not complete until code, docs, and verification are all updated together.

See `AGENTS.md` for repository rules and `docs/CODEX_SETUP.md` for Codex integration guidance.
