# MyWardrobeHelper Documentation

This is the main documentation entry point for GitHub readers.

If you open the `docs/` folder on GitHub, this page is meant to work as the documentation landing page for:

- the Rust backend
- the local web app
- the JSON API
- the MCP/Codex integration
- Codex-powered photo analysis and item-card autocomplete
- manual personal-ChatGPT item suggestion import
- richer item lifecycle and condition metadata
- the native iOS/iPadOS and macOS companion apps
- trusted local logging and audit diagnostics
- storage, backup, export, and local development workflows

For operators, there are two distinct item-suggestion paths:

- live backend-side Codex analysis
- personal ChatGPT bootstrap plus paste-back import

Both are supported first-class, but they solve different workflow needs.

## Contents

- [What the project is](#what-the-project-is)
- [Architecture](#architecture)
- [Quick start](#quick-start)
- [Backend](#backend)
- [Web app](#web-app)
- [JSON API](#json-api)
- [MCP and Codex](#mcp-and-codex)
- [Apple companion apps](#apple-companion-apps)
- [Trusted Connections](#trusted-connections)
- [Logging and Diagnostics](#logging-and-diagnostics)
- [Data layout](#data-layout)
- [Repository structure](#repository-structure)
- [Development workflow](#development-workflow)
- [Detailed docs](#detailed-docs)
- [Current boundaries](#current-boundaries)

## What the project is

`MyWardrobeHelper` is a local-first wardrobe management system for one user.

The project is built around a single rule: the Rust backend is the source of truth.

That backend owns:

- persistence
- business rules
- browser UI rendering
- JSON API responses
- MCP tool behavior
- the state consumed by the iOS client

The Apple companions are clients, not a second backend.

## Architecture

The product has four application surfaces:

1. a Rust backend binary
2. a server-rendered local browser UI
3. a versioned JSON API under `/api/v1`
4. native SwiftUI iOS/iPadOS and macOS companion apps sharing one target

The embedded MCP server is the integration surface for Codex and compatible tools. Photo suggestions have two supported routes: operator-configured backend Codex analysis or a user-directed personal-ChatGPT copy/paste handoff. Both return to the backend for validation. Platform support and the native Mac subset are documented in [IOS.md](IOS.md) and [MACOS.md](MACOS.md).

### Core technical constraints

- one Rust binary
- one SQLite database
- filesystem media storage
- server-rendered HTML only
- no React, Node, Electron, Tailwind, or HTMX stack
- local-first runtime, not cloud-first

## Quick start

The normal startup path is:

```bash
cargo run --locked --release
```

This initializes local data if needed, serves the browser UI and JSON API on loopback, and starts the local MCP listener. It does not expose HTTP on the LAN.

Typical local endpoints:

- operator browser and API: `http://127.0.0.1:8787`
- local MCP listener: `127.0.0.1:8788`

For a physical iPhone or iPad, explicitly enable the companion HTTPS listener with `--lan` and a reachable `--tls-name`; it runs on the base port + 2. Operator HTTP and MCP stay on loopback. Enter the HTTPS endpoint in Connection and verify its CA fingerprint. See [connection setup](CONNECTIONS.md) and the [iOS guide](IOS.md).

### Choose the right suggestion path

- Use Codex through the backend when you want the shortest integrated workflow and the backend machine already has a working local `codex` login.
- Use personal ChatGPT when you want to conserve backend-side Codex quota and do not mind a copy/paste handoff.
- In both cases, the backend still validates and normalizes the item suggestion before save.

## Backend

The backend is implemented in Rust under `src/`.

It is responsible for:

- runtime configuration
- database initialization and migrations
- domain models
- repository access
- service-layer business logic
- media storage
- health checks
- backup and export flows

### Main backend commands

Run each command below separately from the repository root. The server and MCP commands remain active while serving.

### What each command does

- `cargo run --release`
  Starts the full local stack and auto-initializes missing data.
- `cargo run -- init`
  Creates the external data directory and runs SQLite migrations.
- `cargo run -- doctor`
  Checks filesystem readiness, schema health, runtime config, and service-layer access.
- `cargo run -- serve`
  Starts only the web server and JSON API.
- `cargo run -- backup`
  Creates a timestamped SQLite backup.
- `cargo run -- export`
  Writes a structured JSON snapshot of current wardrobe data.
- `cargo run -- logs recent`
  Shows the latest warn/error or failed request/tool records from the local operations log.
- `cargo run -- mcp serve`
  Starts the standalone STDIO MCP server.
- `cargo run -- mcp connect`
  Bridges STDIO to the local MCP listener created by the unified startup path.
- `cargo run -- --log-level debug doctor`
  Runs a command with more verbose operational logging.

### Current backend domain areas

- items
- item media
- locations
- movements
- trips
- trip items
- physical tags

## Web app

The web app is rendered by the Rust backend using templates under `templates/` and assets under `assets/`.

Current browser areas:

- `Dashboard`
- `Items`
- `Locations`
- `Trips`
- `System Status`

### Current web functionality

- create items
- edit items
- delete items
- analyze a photo and prefill item fields in the browser form
- copy a reusable ChatGPT bootstrap prompt and import a pasted suggestion into the same item form
- track richer lifecycle, acquisition, care, condition, fit, and usage-context metadata on item records
- upload item images and videos
- delete item media
- move items between locations
- inspect movement history
- create hierarchical locations
- create trips
- add and update trip packing items
- inspect backend health and runtime details

### Current navigation flow

1. Create locations first.
2. Create items.
3. Upload media on item detail pages.
4. Move items into real storage locations.
5. Create trips and attach items to packing lists.

## JSON API

The backend exposes a local API under:

- `/api/v1`

The [implemented endpoints](API.md#implemented-endpoints) cover health, wardrobe records, item media, locations, trips, tags, pairing and sessions. See the [wire contract](V1_CONTRACT.md) for authorization, update behavior and response examples.

## MCP and Codex

The backend also exposes an MCP tool surface for Codex and compatible clients.

### Current MCP modes

- unified startup with the local MCP bridge on Unix
- standalone STDIO MCP server via `cargo run -- mcp serve`
- local bridge on Unix via `cargo run -- mcp connect`

### Current MCP tool groups

- health
- item listing and item fetch
- item creation
- item deletion
- item photo analysis from a local image path
- item media deletion
- location listing and creation
- item movement and movement history
- trip listing and trip fetch
- trip creation and trip update
- trip item add, update, list, and remove

### Why MCP exists here

It allows Codex to read and act on real local wardrobe state through the same service layer used by the web UI and API.

That avoids:

- HTML scraping
- duplicated business logic
- backend state drifting away from tool behavior

For MCP transport details and examples, see [MCP.md](MCP.md).
For Codex setup, see [CODEX_SETUP.md](CODEX_SETUP.md).

## Apple companion apps

The shared SwiftUI application lives at:

- `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj`

The iPhone and iPad client supports profiles, trusted pairing and session recovery, item browsing/detail/create/edit/delete, item media upload/deletion, optional backend photo analysis, manual ChatGPT suggestion import, and tag lookup. The native Mac presents the supported companion subset in one window; Locations and Trips remain web workflows. The exact support matrix and excluded features are listed in [MACOS.md](MACOS.md).

### iOS setup

1. Start the backend on the Mac. The default command binds the operator HTTP service to loopback:

```bash
cargo run --locked --release
```

2. Open the Xcode project:

- `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj`

3. Run the app on a simulator or a physical device.

4. In the app, set the backend URL:

- simulator on same Mac: `http://127.0.0.1:8787`
- physical iPhone or iPad: enable the separate HTTPS listener with `--lan --tls-name NAME`; verify the CA fingerprint and use the HTTPS URL. See [Connection setup](CONNECTIONS.md).

### Apple validation

Use the [local verification script](VERIFY_LOCAL.md) for shared contract tests, iOS simulator builds/UI tests, and native macOS tests. The [iOS guide](IOS.md) and [Mac support matrix](MACOS.md) list platform-specific destinations and limits.

## Trusted Connections

The Apple companions support trusted-device pairing, Keychain-backed certificate-bundle storage, and keepalive sessions against the backend pairing/session APIs.

[Connection setup](CONNECTIONS.md) covers approval issuance, lease expiry, HTTPS verification and credential migration.

## Logging and Diagnostics

The backend now keeps two local JSONL log streams:

- `logs/operations.log`
- `logs/audit.log`

They are documented in [LOGGING.md](LOGGING.md).

Use `--log-level` or `MYWARDROBEHELPER_LOG_LEVEL` to change operational verbosity.

For a quick terminal summary of the latest local issues, use `cargo run -- logs recent`.

## Data layout

Default runtime storage:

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

### What lives where

- `wardrobe.sqlite3`
  Structured wardrobe data
- `media/items/`
  Uploaded item images and videos
- `backups/`
  Timestamped SQLite copies
- `exports/`
  Structured JSON exports
- `logs/`
  Operational JSONL logs plus audit JSONL history
- `codex/`
  Backend-managed scratch workspace for local photo-analysis runs

### Backup and recovery notes

- `cargo run -- backup` does not include media file bytes
- `cargo run -- export` includes structured metadata, not media binaries
- a full manual recovery should preserve both the database and the media tree

## Repository structure

```text
src/                  Rust backend
templates/            Server-rendered HTML templates
assets/               Static frontend assets
migrations/           SQLite schema migrations
tests/                Integration and smoke tests
ios/                  Shared native iOS/iPadOS and macOS SwiftUI app
docs/                 Documentation
openapi/              API contract files
```

## Development workflow

### Local quality and Apple gates

From the repository root, run `scripts/verify_local.sh` for the locked Rust gates, temporary-data CLI checks, Apple contract tests, iOS UI tests, and unsigned platform builds. See [VERIFY_LOCAL.md](VERIFY_LOCAL.md) for destinations, cleanup behavior, and individual commands.

### Runtime validation

```bash
cargo run -- doctor
```

### Practical local workflow

1. Start the backend with `cargo run --locked --release`. Operator HTTP and the Unix MCP bridge listen on loopback.
2. Open the local browser and authenticate with a one-time operator credential.
3. Pair an Apple client through the verified backend connection.
4. Configure Codex using the [MCP transport for your platform](MCP.md#recommended-local-workflow).
5. Use `backup` for SQLite recovery and `export` for structured JSON. Save media files separately.

## Detailed docs

- [API.md](API.md)
  JSON API endpoints, examples, and error shapes
- [MCP.md](MCP.md)
  MCP transport and tool surface
- [CODEX_SETUP.md](CODEX_SETUP.md)
  Codex integration and local MCP setup
- [IOS.md](IOS.md)
  iPhone/iPad behavior, connection setup, privacy and validation
- [MACOS.md](MACOS.md)
  Native Mac support matrix, reachable workflows and exclusions
- [APPLE_RELEASE.md](APPLE_RELEASE.md)
  Unsigned release artifact and privacy validation
- [CONNECTIONS.md](CONNECTIONS.md)
  Trusted device pairing and persistent local session architecture
- [LOGGING.md](LOGGING.md)
  Local logging, audit trail, and diagnostics behavior
- [TAGS.md](TAGS.md)
  Physical tag model and current scope

## Current boundaries

The project is intentionally constrained.

- local-first, not cloud-first
- single-user, not multi-tenant
- server-rendered web UI, not React or Node based
- iOS and macOS apps are clients, not a second source of truth
- business rules belong in the backend service layer once

Current notable limitations:

- native Locations and Trips workflows are not included; use the web UI
- live NFC/QR scanning, Bonjour discovery, and offline wardrobe storage are not supported
- physical-device development signing is configured locally in Xcode; repository validation uses unsigned builds
