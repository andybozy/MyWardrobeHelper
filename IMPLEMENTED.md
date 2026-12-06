# Implemented Sections

Completed top-level sections are recorded here in chronological order once their acceptance criteria, docs, and verification are all complete.

## SEC-001 - Repository bootstrap and durable project guidance
Completed: 2026-05-25
Summary:
- Initialized the Rust single-binary repository scaffold and placeholder backend module layout.
- Added durable repository guidance, backlog tracking, bootstrap docs, and a native iOS placeholder shell description.
- Cleaned repository hygiene for local data and generated Xcode user files.
Acceptance criteria met:
- The repository builds as a Rust backend binary project.
- AGENTS.md exists and reflects the stable repo rules.
- TODO.md and IMPLEMENTED.md exist in the required format.
- README.md exists and documents the current architecture direction.
- docs/CODEX_SETUP.md, docs/API.md, docs/MCP.md, docs/IOS.md, and docs/TAGS.md exist.
- The repository clearly contains both backend and iOS project directions.
- No Node/Django/React/Tailwind/HTMX stack was introduced.
Notes:
- CLI subcommands, database setup, API, MCP, and richer iOS functionality remain in TODO.md for later sections.

## SEC-002 - CLI, config, data directory, and backend application lifecycle
Completed: 2026-05-25
Summary:
- Replaced the bootstrap stub with a real CLI parser and clean user-facing error handling.
- Added runtime config resolution for host, port, and external data directory paths.
- Implemented `init`, `doctor`, and placeholder `serve`, `backup`, `export`, and `mcp serve` flows backed by a deterministic filesystem layout.
- Documented runtime defaults, command behavior, and data layout in the repository docs.
Acceptance criteria met:
- The backend supports placeholder versions of `init`, `serve`, `doctor`, `backup`, `export`, and `mcp serve`.
- The app resolves and creates the configured data directory layout.
- `README.md` documents the runtime commands and data layout.
- Errors are handled cleanly without panicking for normal user mistakes.
Notes:
- The database file created in this section is a placeholder path anchor; SQLite schema creation and migrations are deferred to `SEC-003`.

## SEC-003 - Database schema, migrations, and startup initialization
Completed: 2026-05-25
Summary:
- Added SQLite support with a migration-backed initial schema.
- Updated `init` to create a real SQLite database and apply migrations.
- Extended runtime validation so the lifecycle commands verify schema readiness instead of only filesystem layout.
- Added integration coverage for schema creation and clear `serve` guidance on uninitialized data directories.
Acceptance criteria met:
- Migrations exist and can create the initial schema.
- Running `init` creates a usable SQLite database.
- Running `serve` against an empty data directory guides the user clearly.
- Basic integration tests exist for schema initialization.
Notes:
- The first schema defines `locations`, `items`, `item_media`, `movements`, `trips`, `trip_items`, and `physical_tags`.

## SEC-004 - Shared domain, repository, and service layer
Completed: 2026-05-25
Summary:
- Added explicit domain models for items, locations, trips, and service-level health snapshots.
- Added a concrete SQLite repository layer for create/list/get basics across items, locations, and trips.
- Added a shared `WardrobeService` and `AppContext` so later transports can reuse the same backend application core.
- Wired the runtime `doctor` flow through the shared service layer and added tests for the core service operations.
Acceptance criteria met:
- Web/UI code does not own business logic.
- API code does not own business logic.
- MCP code does not own business logic.
- A clear backend service layer exists and is positioned for reuse by later transports.
- Tests exist for core service operations where practical.
Notes:
- Current service operations cover health, create/list/get item, create/list/get location, and create/list/get trip.

## SEC-005 - HTTP server, base UI, navigation, and health pages
Completed: 2026-05-25
Summary:
- Added an `axum`-based local HTTP server and server-rendered UI using `askama` templates.
- Added a dashboard page backed by the shared service layer plus a runtime status page backed by doctor checks.
- Added a local stylesheet asset and kept the browser UI free of frontend build tooling.
- Added router-level tests and live `serve` smoke verification for the dashboard and status pages.
Acceptance criteria met:
- Running `serve` starts a local web server.
- The browser UI renders with a base layout and navigation.
- There is a home/dashboard page.
- There is a status/health page.
- CSS/JS remains minimal and local.
Notes:
- The web transport now exists; the JSON API and embedded MCP transports remain the next planned backend surfaces.

## SEC-006 - JSON API foundation and OpenAPI contract
Completed: 2026-05-25
Summary:
- Added a versioned `/api/v1` router with health and server-info endpoints plus item and location list/create/get flows.
- Added a stable JSON error envelope with explicit API error codes.
- Nested the API under the local HTTP server so the browser UI and API share the same backend runtime.
- Added API endpoint tests, current API docs, and a hand-authored OpenAPI document.
Acceptance criteria met:
- `/api/v1/health` exists.
- `/api/v1/server-info` exists.
- The project has a documented JSON error schema.
- First item and location read/write flows are available through the API.
- `docs/API.md` is meaningful and current.
- `openapi/openapi.json` exists and reflects the current API surface.
Notes:
- The initial API focuses on health plus item/location basics; trip, movement, media, and update routes remain future sections.

## SEC-007 - Embedded MCP server and Codex project integration
Completed: 2026-05-25
Summary:
- Added a real embedded MCP server on `mcp serve` using STDIO and newline-delimited JSON-RPC.
- Implemented MCP initialization, `tools/list`, `tools/call`, and a high-value wardrobe tool surface backed by the shared service layer.
- Extended the shared backend core with movement and trip-item operations needed by the MCP tools.
- Updated MCP and Codex setup docs plus the project-local config example for trusted checkouts.
Acceptance criteria met:
- The backend supports `mcp serve`.
- The MCP tool layer is implemented and routed through the service layer.
- `docs/MCP.md` and `docs/CODEX_SETUP.md` clearly explain setup and usage.
- A project-local `.codex/config.toml.example` exists and is current.
- `AGENTS.md` includes the rule directing Codex to use the local wardrobe MCP server for live wardrobe tasks.
- The tool surface includes health, list items, get item, list locations, move item, list trips, and list trip items.
Notes:
- The initial MCP server is STDIO-only and focuses on tools; prompts and resources remain out of scope for now.

## SEC-008 - Item CRUD and backend media storage
Completed: 2026-05-25
Summary:
- Added item list/detail/create/edit flows to the server-rendered UI and item update/media routes to the JSON API.
- Added filesystem-backed media storage plus SQLite metadata persistence for item images and videos.
- Added static media serving for the local browser UI and multipart upload handling for both the UI and API.
- Added service, API, and web tests covering item update, media persistence, upload, and retrieval behavior.
Acceptance criteria met:
- A user can create an item with structured fields.
- A user can view and edit an item.
- A user can upload one or more images/videos for an item.
- Media files are stored on disk and metadata in SQLite.
- Tests exist for core item persistence and media metadata logic.
Notes:
- Media paths remain relative to the configured data directory under `media/items/<item-id>/`.

## SEC-009 - Hierarchical locations and movement history
Completed: 2026-05-25
Summary:
- Added a dedicated locations page with nested parent selection and hierarchy rendering in the server-rendered UI.
- Added dedicated item move flows in the web UI and JSON API so location changes always record movement history.
- Added current-location and movement-history rendering to item detail pages using human-readable location paths.
- Added tests and live smoke verification for nested locations, movement recording, and item movement history through the web and API surfaces.
Acceptance criteria met:
- A user can create nested locations.
- A user can assign an item to a location.
- Moving an item records a `Movement` entry.
- Item detail pages show current location and movement history.
- Equivalent service behavior is available to API and MCP.
- Tests exist for hierarchy and movement recording.
Notes:
- Direct location changes are intentionally routed through the dedicated move endpoints to keep movement history trustworthy.

## SEC-010 - Trips and packing lists
Completed: 2026-05-25
Summary:
- Added trip create/edit/detail flows and packing-list management to the server-rendered UI.
- Added trip CRUD plus trip-item create/update/delete routes to the JSON API.
- Extended the MCP tool surface with trip update, trip-item update, and trip-item removal.
- Added tests and live smoke verification for trip persistence and packing-list status behavior across service, web, API, and MCP layers.
Acceptance criteria met:
- A user can create and edit a trip.
- A user can add/remove items to a trip.
- A trip page shows its packing list clearly.
- Packing list status is persisted.
- Equivalent service behavior is available to API and MCP.
- Tests exist for trip and trip-item persistence.
Notes:
- Packing-list updates remain intentionally simple for now: planned day, status, and notes are editable per trip item.

## SEC-011 - Native iOS app foundation and LAN server connection
Completed: 2026-05-25
Summary:
- Added a real SwiftUI iOS foundation with a stored backend server profile and a practical connection settings screen.
- Added centralized iOS networking and profile storage layers for `/api/v1/health` and `/api/v1/server-info`.
- Added local-network and local HTTP transport plist settings in the Xcode project.
- Updated iOS setup documentation and verified the Swift source with direct type-checking in this environment.
Acceptance criteria met:
- The repository contains a native iOS project.
- The app can store a configurable backend base URL.
- The app can call `/api/v1/health` and `/api/v1/server-info` and display success/failure.
- `docs/IOS.md` explains how to run the backend and connect the iOS app over LAN.
- The iOS app clearly treats the backend as the source of truth.
Notes:
- Full `xcodebuild` simulator/device builds are not available in this environment because the `iphonesimulator` SDK is not installed, so validation used `plutil` plus direct `swiftc -typecheck` instead.

## SEC-012 - iOS item browsing and editing basics
Completed: 2026-05-25
Summary:
- Added backend-backed item list and item detail screens to the native SwiftUI app.
- Added a basic create-item flow that calls `POST /api/v1/items` through the centralized `APIClient`.
- Extended the shared iOS models and networking layer so the item screens reuse the same stored server profile and API contract.
- Updated iOS documentation and verified the expanded Swift source with direct type-checking in this environment.
Acceptance criteria met:
- The app can list items from the backend.
- The app can show an item detail view.
- The app can create at least a basic item record through the API.
- Networking logic remains centralized instead of being scattered across views.
- Additional iOS unit-test targets are still not practical in this environment, but the Swift source is typechecked directly.
Notes:
- The current iOS item flow supports browsing and basic creation; richer item editing remains future work.

## SEC-013 - iOS image/video upload to MyWardrobeHelper
Completed: 2026-05-25
Summary:
- Added a centralized iOS media upload client for `/api/v1/items/:id/media`.
- Added `PhotosPicker`-based image and video selection in the item detail screen.
- Added visible per-upload progress plus backend media refresh after upload completion.
- Updated iOS documentation and validated the expanded Swift source with direct type-checking in this environment.
Acceptance criteria met:
- The app can pick one or more images from the device and upload them to an item.
- The app can pick one or more videos from the device and upload them to an item.
- Upload progress and success/failure are visible.
- The backend stores uploaded files and metadata correctly.
- The item detail flow can show the uploaded media after success.
- `docs/IOS.md` and `docs/API.md` describe the upload behavior.
Notes:
- The current iOS detail screen shows uploaded media metadata rather than full inline image/video previews.

## SEC-014 - Physical tag domain and backend future-ready contracts
Completed: 2026-05-26
Summary:
- Added explicit physical-tag domain models plus backend service and repository operations for tag registration and resolution.
- Added JSON API routes for list/create/get/resolve physical tags with the existing stable error envelope.
- Updated tag documentation and OpenAPI so the current backend contract is explicit and future-ready.
- Added tests and live smoke verification for item-bound and location-bound tag registration and resolution.
Acceptance criteria met:
- The backend has a clear `PhysicalTag` model and service direction.
- `docs/TAGS.md` explains the intended tag model and current backend status.
- There is a clean path for a tag to bind to either an item or a location.
- Added API endpoints are documented and tested.
- No fake “fully complete NFC support” claim is made.
Notes:
- The groundwork is intentionally backend-only here; iOS scanning integration remains the next dedicated section.

## SEC-015 - iOS tag-scanning groundwork and future reader integration
Completed: 2026-05-26
Summary:
- Added a `TagScannerService` abstraction to the iOS app.
- Added a native SwiftUI tag tools screen that resolves tags against the backend API.
- Added an explicit scanner placeholder path that reports live scanning as unavailable instead of faking NFC support.
- Updated iOS and tag documentation to describe the current state honestly.
Acceptance criteria met:
- The iOS app has a clear abstraction for future scanning work.
- `docs/IOS.md` and `docs/TAGS.md` describe the current status honestly.
- No fake NFC support claim is made.
- The groundwork is isolated cleanly enough to evolve without a rewrite.
Notes:
- The current iOS tag flow resolves tags manually against the backend; real NFC/QR scanning remains future work behind the same abstraction.

## SEC-016 - Search, filters, and practical dashboard views
Completed: 2026-05-26
Summary:
- Added shared item filtering support in the backend service and repository layers.
- Added item filter controls in the server-rendered item list and dashboard summary panels for category and status counts.
- Added item query-parameter filtering to the JSON API and optional filter arguments to the MCP `wardrobe.list_items` tool.
- Added tests and live verification for search/filter behavior across service, web, API, and MCP surfaces.
Acceptance criteria met:
- Users can filter items by category, brand, season, location, and status.
- The dashboard shows practical inventory summaries.
- API query parameters support common item filters.
- MCP exposes filtered listing behavior through `wardrobe.list_items`.
- Tests exist for search/filter behavior where practical.
Notes:
- Filtering is intentionally scoped to items for now; location and trip filtering can build on the same approach later.

## SEC-017 - Backup, export, and data durability
Completed: 2026-05-26
Summary:
- Replaced the placeholder export with a real structured JSON snapshot of wardrobe data.
- Kept the SQLite backup flow simple and safe with timestamped database copies.
- Added export-content test coverage so durability output includes real records instead of layout-only metadata.
- Updated repository docs with a clearer recovery story for database backups, JSON exports, and media files on disk.
Acceptance criteria met:
- A backup command safely creates a database backup.
- Export exists in JSON format with real wardrobe data.
- `docs/CODEX_SETUP.md` and `README.md` explain backup/export behavior.
- The repository now has a clear, documented durability and recovery story.
Notes:
- JSON exports include media metadata only; full recovery still needs the `media/items/` filesystem tree alongside the database backup.

## SEC-018 - Quality hardening, reviewability, and repository polish
Completed: 2026-05-26
Summary:
- Verified the project end to end after the full section backlog with current docs, checks, and transport behavior.
- Polished stale repository guidance so `README.md`, `AGENTS.md`, and the transport docs match the implemented product.
- Re-ran the full Rust quality gate and the current iOS fallback validation path.
- Left the repository in a clean state for future section-by-section work.
Acceptance criteria met:
- `README.md` is current.
- `AGENTS.md` is current.
- `docs/API.md`, `docs/MCP.md`, `docs/IOS.md`, and `docs/TAGS.md` are current.
- `fmt`, `clippy`, and tests all pass.
- The repo is in a clean state for future development.
Notes:
- Full iOS `xcodebuild` validation remains limited by the current machine SDK setup, so the project uses the documented fallback validation path.

## SEC-019 - Unified full-stack startup for web, iOS, and Codex
Completed: 2026-05-26
Summary:
- Made `cargo run --release` the default full-stack startup path so one command starts the web UI, JSON API, and a shared Codex MCP listener.
- Added auto-initialization for missing local data during the default startup path so first-run usage no longer needs a separate `init`.
- Added `mcp connect` as a thin STDIO bridge so Codex can attach to the running backend instead of spawning a second wardrobe process.
- Updated README, MCP/Codex docs, iOS docs, and the repo-local Codex config example to document the one-command workflow.
Acceptance criteria met:
- One command starts the backend for browser use.
- The same backend instance is reachable from iOS over LAN.
- Codex can connect to the already-running backend through MCP.
- The workflow is documented in the current repository docs.
- Focused verification passed for CLI parsing, MCP behavior, and live startup smoke checks.
Notes:
- The shared MCP listener currently uses a local TCP bridge on `127.0.0.1:<http-port + 1>`; standalone `mcp serve` remains available for direct STDIO-only use.

## SEC-020 - iOS build verification and status-surface cleanup
Completed: 2026-05-26
Summary:
- Fixed stale runtime-status messaging so the browser status page reports the current HTTP, API, and MCP transport surface accurately.
- Repaired the SwiftUI iOS view models so the app compiles cleanly against the iPhoneOS SDK with current Swift concurrency and `ObservableObject` requirements.
- Tightened the media upload progress callback so UI state updates hop back to the main actor explicitly.
- Updated iOS documentation with the explicit `DEVELOPER_DIR` and compile-only validation commands that work on this machine.
Acceptance criteria met:
- The status page no longer claims the API and MCP surfaces are placeholders.
- The iOS project compiles successfully against the connected iPhone target when code signing is disabled for verification.
- Rust formatting, clippy, and the full Rust test suite pass after the fixes.
- `docs/IOS.md` documents the working validation path for this environment.
Notes:
- A fully signed terminal `xcodebuild` still depends on local signing/keychain state; compile-only device validation succeeded with `CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO`.

## SEC-021 - GitHub-facing project guide
Completed: 2026-05-26
Summary:
- Added a single GitHub-friendly guide that explains the backend, web app, iOS app, API, MCP integration, startup flow, storage layout, and verification workflow together.
- Kept the guide high-level and linked it to the deeper surface-specific docs already maintained in the repository.
- Linked the new guide from `README.md` so repository visitors have an immediate entry point.
Acceptance criteria met:
- The repository now has one concise onboarding guide for GitHub readers.
- The guide covers the backend, browser UI, iOS app, API, and MCP surfaces together.
- The guide points readers to the more detailed docs for each surface.
- The README exposes the guide clearly.
Notes:
- This section is documentation-only and does not change runtime behavior.

## SEC-022 - Codex-bin photo analysis and realtime item autocomplete
Completed: 2026-05-26
Summary:
- Added a backend-owned photo-analysis integration that shells out to the local `codex` CLI with image input and a strict output schema.
- Added one canonical structured suggestion shape and reused it across the backend service layer, JSON API, web item form, iOS create flow, and MCP.
- Added realtime browser-side item-form prefilling plus iOS photo-based prefilling during item creation.
- Updated `doctor`, README, docs, and OpenAPI so the local Codex dependency and the new import surface are explicit.
Acceptance criteria met:
- The backend exposes a shared item-photo analysis path without duplicating business logic in transports.
- The browser item form can analyze a photo and prefill the editable item fields.
- The iOS create-item flow can analyze one selected photo and prefill the same field set.
- The JSON API exposes a documented item-photo analysis route with a stable response shape.
- MCP exposes an item-photo analysis tool backed by the same backend service.
- `doctor` reports whether the local `codex` binary integration is ready.
- Docs and OpenAPI are updated.
- Relevant backend checks and iOS compile validation pass.
Notes:
- This section depends on the backend machine having a working local `codex` CLI login.
- The structured final message written by `codex` is treated as the source of truth, not noisy stdout/stderr.

## SEC-023 - External personal ChatGPT bootstrap and parsable item import
Completed: 2026-05-26
Summary:
- Added one canonical `MWH_ITEM_SUGGESTION_V1` envelope plus a reusable backend-owned bootstrap prompt for personal ChatGPT item-photo analysis.
- Added backend parsing and validation for pasted ChatGPT responses and normalized the result through the same shared suggestion model used by the Codex-backed photo-analysis flow.
- Added browser and iOS create-item flows to copy the bootstrap prompt, paste a ChatGPT response, and prefill the item form automatically.
- Added JSON API routes, OpenAPI updates, and documentation for the manual ChatGPT path across backend, web, and iOS surfaces.
Acceptance criteria met:
- The project has one documented canonical response format for externally generated item suggestions.
- A user can copy one bootstrap prompt and reuse it in their own ChatGPT account for repeated item-photo analysis.
- Web can paste a ChatGPT response and prefill the item form automatically.
- iOS can paste a ChatGPT response and prefill the create-item flow automatically.
- The backend validates pasted content and rejects malformed or non-conforming payloads clearly.
- The imported suggestion shape matches the same field model used by the Codex-backed analysis flow.
- `docs/API.md`, `docs/IOS.md`, `docs/CODEX_SETUP.md`, and `docs/README.md` explain the manual ChatGPT path clearly.
Notes:
- The manual ChatGPT path reduces dependence on backend-side Codex quota without changing backend ownership of parsing and field normalization.
- The parser accepts one outer fenced JSON block when present and rejects malformed or non-conforming payloads through the standard API error envelope.

## SEC-024 - Richer item lifecycle, condition, and usage metadata
Completed: 2026-05-26
Summary:
- Added a second SQLite migration plus a shared backend item model that now carries richer lifecycle, acquisition, care, fit, condition, and usage-context metadata.
- Added backend-owned derived usage metrics so `last_used_on`, `wear_count`, and `cost_per_wear` are computed once in the Rust service/repository layer and then reused across every transport.
- Updated the web UI, JSON API, MCP tool surface, OpenAPI contract, item suggestion flows, and the native iOS client to create, display, and update the richer item metadata consistently.
- Kept the older single `season` field compatible by deriving it from the richer multi-value `usage_contexts` model when seasonal contexts are present.
Acceptance criteria met:
- Each item can store an approximate remembered-use note.
- Each item can store explicit tracked use dates and expose a derived last-use date.
- Each item can store a production date or production year.
- Each item can store acquisition metadata including acquired date, purchase price, source, and provenance type.
- Each item can store care metadata including care instructions, last clean date, last repair date, and a needs-repair flag.
- Each item can store structured condition information with an overall condition level plus specific issues.
- Seasonal metadata is extended through a multi-value `usage_contexts` model.
- Each item can store fit and alteration notes.
- The backend derives and exposes wear count and cost-per-wear when the source data is available.
- The lifecycle model distinguishes active, archive, for-sale, donate, repair, and lent-out states.
- The same metadata is supported through the backend domain/service layer, SQLite schema, web UI, JSON API, MCP, iOS client, and suggestion/import flows where relevant.
- Tests exist for create/read/update behavior and the introduced metadata behavior.
Notes:
- The migration keeps older rows valid and derives `season` from `usage_contexts` for compatibility instead of forcing a destructive reset.
- Exact tracked use dates remain distinct from approximate remembered-use notes.

## SEC-025 - Codex and direct-ChatGPT operator workflow cleanup
Completed: 2026-05-26
Summary:
- Aligned the repository-scoped Codex config example, Codex setup guide, AGENTS guidance, README workflow notes, and user-facing docs with the current shared-backend MCP attach flow.
- Clarified the operator decision boundary between backend-side Codex item-photo analysis and the personal ChatGPT bootstrap-and-paste path.
- Tightened the manual ChatGPT instructions so the supported prompt-copy, upload, paste-back, and backend-validation flow is described consistently from browser, iOS, API, and repository-operator points of view.
Acceptance criteria met:
- `.codex/config.toml.example` reflects the current repository-local Codex attach flow and data-directory expectation.
- `docs/CODEX_SETUP.md`, `AGENTS.md`, and `README.md` are aligned on the current Codex workflow.
- Repository guidance now separates Codex runtime/configuration concerns from backend feature sections clearly enough for future backlog work.
- The manual personal-ChatGPT path is documented from the user's point of view, including when to choose it instead of backend-side Codex analysis.
- The direct-ChatGPT instructions include a reusable bootstrap flow, the expected structured response format, and the exact paste-back/import path.
- The docs explain the tradeoffs between the local Codex path and the personal ChatGPT path, including convenience, quota, privacy boundary, and backend validation.
- The manual ChatGPT workflow is described consistently across the browser, iOS, API, and Codex setup docs where relevant.
- Documentation examples use the current command surface and avoid stale configuration assumptions.
Notes:
- This section stayed documentation- and workflow-focused and did not change runtime behavior.
- `SEC-026` remains the next cleanup section for broader post-implementation drift across help text and examples.

## SEC-026 - Post-implementation drift cleanup across docs, help text, and examples
Completed: 2026-05-26
Summary:
- Audited the repository for stale wording and outdated examples after the richer item-metadata and operator-workflow sections.
- Fixed the CLI help text so `run`, `serve`, `export`, and `--lan` describe the current behavior instead of older placeholder wording.
- Refreshed the public item-suggestion examples and test fixtures so the `MWH_ITEM_SUGGESTION_V1` shape matches the current shared suggestion model with `usage_contexts`, condition fields, and fit/alteration notes.
- Removed stale “basic item” and placeholder wording across README-level and iOS-facing docs, and refreshed storage-layout summaries to include the managed `codex/` scratch directory.
Acceptance criteria met:
- `src/cli.rs` help text no longer describes `export` as a placeholder flow and now explains the current `run`, `serve`, and `--lan` behavior.
- `docs/API.md` example payloads for `POST /api/v1/items/analyze-photo` and `POST /api/v1/items/import-suggestion` include the current suggestion fields such as `usage_contexts`, `condition_level`, `condition_issues`, `fit_notes`, and `alteration_notes`.
- The manual `MWH_ITEM_SUGGESTION_V1` examples used in docs and test fixtures were refreshed to match the current shared suggestion model.
- `README.md`, `docs/README.md`, `docs/IOS.md`, and `ios/README.md` remove stale “basic item” or “placeholder” language where richer item creation and metadata flows already exist.
- `docs/README.md` storage-layout docs now include the current `codex/` scratch directory.
- The iOS-facing docs now describe the current create-item flow with richer metadata entry, backend photo analysis, and the manual ChatGPT import path consistently.
- Repository-level workflow docs distinguish config defaults from command-specific runtime behavior clearly enough to avoid ambiguity.
- Documentation examples and support text were reviewed against the current Rust domain model, OpenAPI contract, and iOS client models before completion.
Notes:
- This section focused on operator truthfulness and example drift, not new runtime functionality.

## SEC-027 - iOS connection timeout diagnostics and LAN troubleshooting
Completed: 2026-05-26
Summary:
- Improved the iOS connection-test flow so common local-network misconfigurations fail with targeted guidance instead of a generic timeout.
- Added client-side preflight validation for `0.0.0.0` and for loopback URLs on physical-device builds before the app waits on a doomed network request.
- Added clearer connection-screen guidance and iOS troubleshooting docs for simulator-safe loopback URLs versus physical-device LAN URLs and bind-mode expectations.
Acceptance criteria met:
- On a physical iPhone or iPad build, entering `127.0.0.1` or `localhost` for the backend URL now fails fast with a clear message instead of waiting for a network timeout.
- Timeout and transport failures from the iOS connection test now include actionable guidance about using a LAN URL and running the backend in a LAN-accessible mode.
- The iOS connection screen guidance and `docs/IOS.md` now explain simulator testing versus physical-device LAN testing consistently.
- The iOS source remains type-consistent and the documented iOS build validation path passes.
Notes:
- This section stayed focused on diagnostics and operator clarity and did not add Bonjour discovery or pairing logic.
- The backend remains the source of truth; this is a client-side troubleshooting improvement.

## SEC-028 - iOS bootstrap prompt copy-box refinement
Completed: 2026-05-26
Summary:
- Refined the manual personal-ChatGPT import area in the iOS create-item flow so the reusable bootstrap prompt appears inside a copy-ready text box instead of plain inline text.
- Kept the existing `Copy Bootstrap Prompt` action while making the prompt itself easier to inspect, select, and reuse directly in the app.
- Updated the iOS docs to describe the copy-ready prompt box accurately.
Acceptance criteria met:
- The iOS create-item flow now shows the fetched bootstrap prompt in a copy-ready box.
- The existing copy flow remains available.
- The documented iOS build validation path still passes after the UI change.
- `docs/IOS.md` matches the current UX.
Notes:
- `SEC-029` remains the next unfinished iOS item-editing section.

## SEC-030 - iOS manual import response UX reliability
Completed: 2026-05-26
Summary:
- Clarified the manual personal-ChatGPT import area in the iOS create-item flow by making the bootstrap prompt box explicitly read-only and separately labeling the paste-response target.
- Added visible import-progress and post-import feedback so the action no longer feels inert when tapped.
- Updated the iOS documentation so the operator guidance matches the current two-box manual import UX.
Acceptance criteria met:
- The bootstrap prompt is shown in a clearly labeled read-only copy-ready box.
- The pasted-response area is clearly labeled as the import target.
- The import action shows visible in-progress or result feedback and no longer appears inert.
- The documented iOS build validation path passes after the UI change.
Notes:
- `SEC-029` remains the next unfinished iOS item-editing section.

## SEC-031 - Suggestion-model coverage for richer create-item prefills
Completed: 2026-05-26
Summary:
- Extended the shared item-suggestion/import model so pasted `MWH_ITEM_SUGGESTION_V1` responses and backend photo-analysis payloads can carry richer lifecycle, remembered-use, tracked-use, acquisition, care, and repair-related metadata.
- Updated the backend import/analyzer paths, browser/manual import mapping, and iOS create-item apply logic so supported richer suggestion fields prefill the create form before save.
- Refreshed the API examples and shared test fixtures so the richer suggestion shape is explicit and stays aligned with the current create-item model.
Acceptance criteria met:
- The shared suggestion payload can now carry richer create-item fields such as lifecycle, remembered-use, tracked-use dates, acquisition, care, and repair-related metadata where relevant.
- The backend import path validates and preserves those fields in the normalized suggestion model.
- The iOS create-item flow applies all supported richer suggestion fields from a pasted `MWH_ITEM_SUGGESTION_V1` response before item creation.
- The browser/manual import path stays aligned with the same shared suggestion model.
- The relevant API/docs/examples were updated so the richer suggestion shape is explicit and current.
- Rust checks and the documented iOS build validation path pass.
Notes:
- This section focused on richer suggestion-prefill coverage, not the broader existing-item edit flow still tracked in `SEC-029`.

## SEC-029 - iOS item editing and backend PATCH flow
Completed: 2026-05-26
Summary:
- Added a native iOS edit-item sheet from the item detail screen that reuses the existing backend item model and submits updates through `PATCH /api/v1/items/:id`.
- Extended the iOS item-detail view model so updates stay centralized in the networking layer and the edited item state refreshes in place after save.
- Enabled iOS-side editing of the richer lifecycle, care, condition, fit, and usage-context metadata introduced earlier, without changing backend business rules.
- Updated the iOS-facing docs and high-level README summaries so the app no longer reads as create-only.
Acceptance criteria met:
- The iOS app can open an edit flow for an existing item and submit changes through the backend JSON API.
- The richer item metadata introduced in `SEC-024` can be updated from iOS.
- The iOS docs describe the edit-item capability and remaining limitations honestly.
- The documented iOS build validation path passes.
Notes:
- This section stayed focused on item editing and did not expand into offline sync or a broader UI redesign.

## SEC-032 - iOS create-item inline error feedback
Completed: 2026-05-26
Summary:
- Added inline create-status feedback to the iOS create-item sheet so backend/API failures are visible where the operator taps `Create`.
- Kept successful creates dismissing the sheet normally while exposing backend validation or transport failures in a dedicated status section.
- Updated the iOS docs so the current create flow now explicitly includes inline feedback for rejected or failed creates.
Acceptance criteria met:
- Tapping `Create` with invalid or rejected data now shows an inline message inside the create-item sheet.
- The create flow still dismisses normally on success.
- The documented iOS build validation path passes.
Notes:
- This section stayed focused on create-item feedback and did not expand into a broader offline/error-state redesign.

## SEC-035 - Automatic pending-migration application on backend startup
Completed: 2026-05-26
Summary:
- Updated backend context opening so pending SQLite migrations are applied automatically whenever the backend opens an existing initialized data directory for normal runtime use.
- Added regression coverage for the exact drift case where an older initialized database could previously pass health checks but fail newer item queries at runtime.
- Updated operator docs so normal local startup is documented as migration-safe and manual `init` is positioned as the explicit bootstrap/migration command rather than a mandatory post-pull runtime step.
Acceptance criteria met:
- Opening the backend context for `run`, `serve`, `mcp serve`, and export-backed flows now applies pending SQLite migrations on an existing initialized data directory.
- The item/API/web surfaces no longer fail with an internal server error solely because a newer migration file exists and the user did not rerun `init` manually first.
- Regression tests cover the case of an older initialized schema being opened by newer code.
- The relevant operator docs no longer imply that a separate manual migration step is always required after every schema change before normal local use.
Notes:
- `doctor` still remains a non-destructive diagnostic path for its web/status usage, while normal runtime context opening performs the migration advance.
- `init` remains the explicit data-directory bootstrap command.

## SEC-033 - Physical tag MCP tools and Codex tag workflows
Completed: 2026-05-26
Summary:
- Exposed the existing physical-tag backend capabilities through the embedded MCP server so Codex can list, fetch, register, and resolve tags against live wardrobe state.
- Routed every MCP tag operation through the existing shared backend service layer instead of duplicating repository logic.
- Updated MCP, Codex-setup, and tag docs so the Codex-facing physical-tag workflow and current scope are explicit.
- Added MCP test coverage and a live STDIO smoke check for tag listing, registration, fetch, validation failure, and resolution.
Acceptance criteria met:
- The MCP tool surface includes tag listing, tag fetch, tag registration, and tag resolution.
- The MCP tag tools call the shared backend service layer rather than duplicating repository logic.
- `docs/MCP.md`, `docs/CODEX_SETUP.md`, and `docs/TAGS.md` describe the tag tool workflow and current scope accurately.
- Backend tests cover the new MCP tag tools where practical.
- Rust formatting, clippy, tests, and an MCP smoke check pass.
Notes:
- This section focused on tag MCP parity and operator workflow only; tag editing and deletion remain the next dedicated physical-tag lifecycle section.

## SEC-034 - Physical tag editing and deletion parity
Completed: 2026-05-26
Summary:
- Added a safe backend path for updating and deleting physical tags after registration through the shared service and repository layers.
- Brought the JSON API and MCP surfaces into parity for the full physical-tag lifecycle by adding tag update and delete operations.
- Updated API, MCP, tag docs, and OpenAPI so the new update/delete behavior and error cases are explicit.
- Added service, API, and MCP coverage for the updated physical-tag lifecycle.
Acceptance criteria met:
- A user or Codex can update a tag's label, notes, or binding through the backend.
- A user or Codex can delete a physical tag cleanly.
- API and MCP docs describe the update/delete behavior and error cases.
- Tests cover the updated physical-tag lifecycle behavior.
Notes:
- This section focused on the tag lifecycle itself and still leaves scanner integrations out of scope.

## SEC-036 - Trusted device pairing, certificates, and resilient local sessions
Completed: 2026-05-26
Summary:
- Reframed the broad trusted-device connection work into a concrete design-first section plus explicit follow-on implementation sections for backend primitives and the iOS client.
- Added a dedicated connection architecture document that defines the planned trusted-device pairing flow, backend-issued certificate direction, one-session-per-device model, heartbeat behavior, reconnect handling, and tracked connection metadata.
- Updated the main repository docs so the current HTTP-only device model is clearly described as transitional and the stronger future connection architecture is easy to find.
Acceptance criteria met:
- The repository now has a documented trusted-device pairing model for the local-first product, including device identity, approval flow, revocation direction, and re-pairing behavior.
- The design commits to a stronger certificate-backed local trust mechanism rather than leaving future trust implicit.
- The design specifies one persistent authenticated session per paired device, including keepalive behavior, stale-session cleanup, reconnect semantics, and duplicate-session handling.
- The design specifies useful backend-tracked connection metadata such as paired device identity, certificate fingerprint, last seen time, session status, transport address, and disconnect reason.
- The iOS pairing and reconnect flow is documented clearly enough to guide later implementation.
- The design preserves the Rust backend as the source of truth and remains local-first, single-binary, and inspectable.
- The transport and trust behavior are documented in `README.md`, `docs/API.md`, `docs/IOS.md`, and `docs/CONNECTIONS.md`.
Notes:
- The actual runtime implementation was deliberately split into `SEC-037` and `SEC-038` so the design, backend primitives, and iOS client can each be reviewed and completed honestly.

## SEC-037 - Backend trusted-device pairing and persistent session primitives
Completed: 2026-05-26
Summary:
- Added backend pairing approvals, trusted device records, certificate issuance support, and persistent device-session persistence on top of the local-first Rust backend.
- Added backend API endpoints for pairing approval creation, pairing completion, trusted-device listing, and device-session open/heartbeat/close/list operations.
- Added certificate-backed session validation using backend-issued device certificates plus duplicate-session replacement and heartbeat-expiry primitives.
- Added regression coverage across service and API layers for the pairing and device-session lifecycle.
Acceptance criteria met:
- The backend can issue and validate short-lived pairing approvals.
- The backend can register and persist trusted devices with certificate-backed identity metadata.
- The backend can accept one persistent authenticated session per paired device and track connection state.
- The backend enforces keepalive or heartbeat expiry and duplicate-session handling.
- Tests cover backend pairing/session lifecycle behavior where practical.
Notes:
- This section focused on backend primitives and contracts only; the native iOS pairing and reconnect client remains the next dedicated section in `SEC-038`.

## SEC-038 - iOS trusted-device pairing and persistent session client
Completed: 2026-05-26
Summary:
- Added the native iOS pairing and reconnect flow on the existing connection screen using the backend pairing/session APIs from `SEC-037`.
- Added Keychain-backed storage for the trusted-device certificate bundle so the paired device identity survives app restarts without moving mutable trust data into the app binary.
- Added trusted-session open, heartbeat, reconnect, disconnect, and forget-device behavior in the shared iOS connection view model.
- Updated the iOS and connection docs so the current certificate-backed flow is described honestly, including the fact that it still rides on the ordinary local JSON API rather than full mutual TLS.
Acceptance criteria met:
- The iOS app can complete trusted-device pairing against the backend.
- The iOS app can store its paired-device identity securely enough for the chosen local trust model.
- The iOS app can establish and maintain a persistent authenticated session with reconnect behavior.
- The iOS docs describe the pairing and reconnect flow honestly.
- The documented iOS build validation path still passes.
Notes:
- The current trust model uses a backend-issued device bundle stored in Keychain. Future hardening can still move private-key generation fully on-device or add stricter transport-level proof without rewriting the client UX.

## SEC-039 - Comprehensive local logging, audit trail, and diagnostics
Completed: 2026-05-26
Summary:
- Added a real local JSONL logging foundation under `.data/logs/` with separate operational and audit streams plus simple size-based rotation.
- Added configurable operational verbosity through `--log-level` and `MYWARDROBEHELPER_LOG_LEVEL`, then wired logs through CLI startup, migrations, HTTP/API requests, MCP requests/tool calls, media filesystem operations, backup/export flows, and the shared service-layer audit events.
- Added doctor/status visibility for log paths and log level plus a dedicated logging guide that explains storage, redaction, retention, and troubleshooting workflows.
- Added tests for log-level parsing and representative redacted operation/audit emission behavior, then live-smoked the request/audit path against a throwaway local data directory.
Acceptance criteria met:
- The backend writes structured logs with timestamp, level, target, message, and contextual fields for normal runtime behavior.
- Logs are emitted both to the terminal and to persistent local files under the configured data directory.
- The log file layout is deterministic and local-first.
- Log verbosity is configurable through CLI and environment configuration.
- HTTP/API requests and MCP tool calls include route/tool context, status or success, duration, and request identifiers in operational logs.
- Important state-changing operations emit audit records, including item, location, trip, tag, pairing, and session lifecycle events.
- Sensitive fields such as private keys, session tokens, certificate PEM blobs, and pairing codes are redacted in persistent logs.
- The log system has a documented rotation policy, doctor/status visibility, and dedicated documentation.
- Tests cover logging configuration and representative log/audit emission behavior.
Notes:
- The current implementation keeps the stack dependency-light and grep-friendly by using a small in-repo logger rather than adding a remote or SaaS logging dependency.

## SEC-040 - Item and item-media deletion across transports
Completed: 2026-05-26
Summary:
- Added shared service-layer delete flows for wardrobe items and individual item media, including filesystem cleanup for media files and cleanup of physical tags bound to deleted items.
- Added delete behavior across the browser UI, JSON API, MCP tools, and the native iOS item-detail flow so item removal is not stranded in one transport.
- Updated API, MCP, README, iOS, and OpenAPI docs so item and media deletion are part of the documented product surface instead of a future note.
- Added service, API, web, and MCP coverage plus iOS build validation for the new delete behavior.
Acceptance criteria met:
- A user can delete an item through the backend and have dependent backend state cleaned up appropriately.
- A user can delete one media attachment from an item through the backend and have the filesystem file removed.
- Equivalent delete behavior is available through the web UI, JSON API, and MCP.
- The native iOS client exposes practical delete actions for items and item media.
- The relevant docs and OpenAPI contract are current.
Notes:
- Media cleanup is best-effort across the database/filesystem boundary, but the shared service now explicitly removes the on-disk media files and prunes empty item-media directories during delete flows.

## SEC-041 - Analyze-photo failure diagnostics and startup lifecycle cleanup
Completed: 2026-05-26
Summary:
- Removed the redundant second migration/open-context pass from the self-bootstrapping `run` path by reusing a no-migration context open after `init`, and softened runtime handling for derived `logs/` and `certs/` directories so old data dirs do not need a re-init just to start.
- Added structured API error metadata to HTTP request logs so failed API requests, including `POST /api/v1/items/analyze-photo`, now log `warn` entries with `error_code` and `error_message` instead of only a bare `400`.
- Added regression coverage for recreating runtime directories during context open and live-smoked a fresh startup plus a failing analyze-photo request against a throwaway data dir.
- Updated the logging and API docs so the improved request-failure diagnostics are part of the documented operator workflow.
Acceptance criteria met:
- A single `cargo run --release` startup no longer runs the same migration/open-context readiness path twice for one self-bootstrapped backend process.
- Startup operations logs are cleaner and no longer duplicate back-to-back migration-ready records for the same launch in the self-bootstrap path.
- Failed `POST /api/v1/items/analyze-photo` requests now log route, status, request id, failure code, and backend message in persistent logs.
- The added diagnostics do not leak sensitive request payload contents into persistent logs.
- Tests and smoke checks cover the cleaned startup path and the improved analyze-photo failure logging behavior.
Notes:
- This section fixed the concrete issues observed in the local logs rather than only filtering the symptoms out of the logger output.

## SEC-042 - Richer local debugging and operator inspection surfaces
Completed: 2026-05-26
Summary:
- Added a shared recent-issues reader over the local operations log and used it to power a new `cargo run -- logs recent` helper, a `recent_issues` doctor summary, and a recent-issues section on the browser System Status page.
- Improved recent-issue summaries so failed HTTP/API requests and failed MCP tools surface cleaner route/tool summaries, request IDs, and structured failure markers from the local logs.
- Extended MCP failure logging to include structured `error_code` and `error_message` fields for failed tool calls, improving correlation beyond just tool name and success/failure.
- Expanded the logging and operator docs with concrete local debug workflows, request-id grep patterns, MCP tool filtering, and common local problem areas.
Acceptance criteria met:
- The backend now exposes a practical debugging story for recent failures through the status page, doctor output, and a lightweight CLI helper.
- API-visible failures are easier to correlate through request IDs and structured error metadata in persistent logs.
- MCP-visible failures are easier to correlate through tool name, request id, and structured failure details in logs.
- The docs now include concrete local debug workflows and common problem categories.
- The debugging additions remain local-first and lightweight with no remote observability stack.
Notes:
- `logs recent` intentionally avoids initializing the logger for its own command so the helper does not pollute stdout or append a fresh startup record just to read existing issues.

## SEC-043 - Manual item-suggestion import robustness and clearer failure feedback
Completed: 2026-05-26
Summary:
- Made the shared backend manual-import parser more tolerant of real pasted chat output by accepting the first fenced JSON block from a longer response and normalizing common paste artifacts such as smart double quotes and zero-width spacing.
- Replaced the raw parse failure path with a more actionable invalid-JSON message that explains the likely operator mistake, especially when the pasted content looks like a JavaScript or Python-style object instead of strict JSON.
- Updated the iOS create-item flow so import failures are surfaced explicitly as `Import failed: ...` and keep focus on the paste box instead of looking like a silent no-op.
- Added backend tests for chat-style fenced imports and the improved invalid-JSON guidance, then revalidated the iOS build.
Acceptance criteria met:
- The backend accepts a pasted fenced JSON block even when harmless surrounding prose is present.
- The backend normalizes common paste artifacts that do not change intended JSON meaning.
- Invalid pasted content now returns a more actionable failure message.
- The iOS create-item flow surfaces import failure explicitly instead of silently doing nothing.
- Tests cover the tolerant extraction path and clearer invalid-JSON feedback.
Notes:
- The parser remains conservative: it does not try to coerce arbitrary “almost JSON” into valid data, but it now handles the common real-world paste shapes more gracefully.

## SEC-044 - iOS inline item-form validation and explanatory error UX
Completed: 2026-05-26
Summary:
- Added shared iOS item-form validation rules for create and edit flows, covering required name, ISO date fields, recorded-use date lists, production date format, purchase price, and validated choice fields such as lifecycle state, provenance type, and condition level.
- Added a red validation summary section plus inline red field explanations so common mistakes are visible directly in the app instead of looking like a silent no-op.
- Mapped common backend validation failures back onto the relevant iOS fields where practical so the app can still explain server-side rejections in-field.
- Updated iOS docs and verified the iPhoneOS build after adding the validation system.
Acceptance criteria met:
- The iOS create-item flow shows a clear validation summary when the form has invalid values.
- Invalid fields are shown inline in red with a short explanation.
- The iOS edit-item flow uses the same validation rules and inline field feedback.
- Common backend validation failures are mapped back onto the relevant iOS fields where practical.
- The documented iOS build validation path still passes.
Notes:
- The backend remains the source of truth for final validation, but the app now catches and explains the most common mistakes before the request leaves the device.

## SEC-045 — Stabilize shared API contracts

- Restore the mandatory Rust checks and pin the supported build toolchain.
- Define the shared iOS and native macOS companion scope and the v1 security, error, update, and media contracts.
- Verify Rust, OpenAPI, MCP, and Swift against shared fixtures and run unsigned Apple contract tests on both platforms.

## SEC-052 — Automate local verification

- QA-001. Run the frozen gates with isolated data, unsigned Apple tests, cleanup and precise failure diagnostics.

## SEC-051 — Build the native Mac companion

- MAC-001. Adapt shared UI and platform services and verify native Debug and Release and iOS regressions.

## SEC-050 — Secure Apple connection profiles and sessions

- IOS-002. Validate server profiles, pin trust for LAN, authorize requests and bound session recovery.

## SEC-046 — Restrict pairing to the local operator

- AUTH-001. Authorize enrollment approvals, classify every route and enforce expiring single-use codes.

## SEC-047 — Authenticate devices with proof and HTTPS

- AUTH-002. Verify one-use P-256 challenges, enforce expiring and revocable leases, retire old enrollments, and serve the external device API over pinned HTTPS.

## SEC-048 — Protect local browser mutations

- AUTH-003. Require a session-bound CSRF token for forms, login, logout and browser API mutations.

## SEC-049 — Protect local data and diagnostics

- SAFE-001. Create private data by default, diagnose existing permissions, provide explicit recoverable repair, and redact sensitive diagnostics.

## SEC-053 — Apply partial updates consistently

- PATCH-001. Apply the frozen tri-state contract to item, trip, packing entry and physical tag updates in REST, MCP and the Apple item form. Preserve independent concurrent edits and exercise all three field states.

## SEC-054 — Stream and validate wardrobe media

- MEDIA-001. Enforce the existing upload, analysis and download policy on the server and Apple clients. Keep requests bounded, publish a validated batch together and support seeking in videos.

## SEC-061 — Create consistent SQLite snapshots and exports

- BACKUP-001. Create private, integrity-checked SQLite snapshots and JSON exports from one database state, including active WAL transactions. Keep the backup database-only and verify recovery on throwaway data.

## SEC-062 — Keep item navigation and detail state in sync

- IOS-001. Reflect creation, edits and deletion in the item list, preserve item details when media fails and discard late responses. Exercise the normal app flow in an isolated simulator.

## SEC-055 — Validate referenced wardrobe records

- DATA-001. Validate reference IDs and resource compatibility in the backend. Return the same 400, 404 or 409 outcomes in REST and MCP for missing, malformed, incompatible or concurrently deleted records.

## SEC-064 — Complete the native Mac companion workflows

- MAC-002. Provide the accepted native Mac window, navigation, keyboard, clipboard, file and manual tag workflows. Verify the supported operations against an authenticated local test backend.

## SEC-056 — Verify nested mutation ownership and affected rows

- DATA-002. Check the requested trip, child and actual affected row inside one write transaction. Verify missing, cross-parent and repeated actions in REST and MCP and terminal session close behavior.

## SEC-063 — Report individual media selection and transfer outcomes

- IOS-003. Keep each selection or transfer error visible, enforce documented media limits, and report real byte progress and cancellation for an atomic upload batch. Exercise the normal picker/upload UI and transport with isolated fixtures.

## SEC-057 — Recover interrupted media publications and deletions

- DATA-003. Persist the intent of each media batch and pending deletion, scope cleanup to owned files, and reconcile interrupted operations on startup. A new forward-only migration is exercised from the prior schema. Test filesystem and database failure boundaries, live competing work, and restart idempotence.

## SEC-065 — Validate unsigned Apple release products

- REL-001. Populate app icons for iOS and Mac, preserve the installed app identity, scope ATS and sandbox capabilities, ship an accurate privacy declaration, and inspect Debug/Release product contents without using distribution credentials.

## SEC-058 — Validate calendar dates across wardrobe workflows

- DATA-004. Validate actual Gregorian dates for item and trip inputs, chronological trip ranges and suggestion fields while preserving omitted historical values. Keep the documented production year and free-text packing day formats.

## SEC-059 — Show actionable web errors and redact diagnostics

- WEB-001. Return useful HTML messages for missing resources, invalid form values, conflicts and transient service problems. Correlate unexpected API and web failures with a sanitized cause and request ID. Keep absolute paths and raw operational diagnostics in the local CLI.

## SEC-060 — Bound and isolate photo analysis processes

- ANALYZE-001. Give backend photo analysis a concurrency ceiling, a deadline, process-tree cleanup and recovery of abandoned private workspaces. Constrain model-operated tools to the selected photo workspace, disable unrelated integrations, validate the result and retain personal ChatGPT import. Exercise local fake processes and an isolated no-model sandbox probe.

## SEC-066 — Automate repository quality and security checks

- CI-001. Verify Rust, OpenAPI, migrations, dependency advisories and licenses, full Git history, coverage and Apple products using pinned tools on appropriate runners. Record hosted evidence before closing the unit.

## SEC-067 — Reconcile operator and developer documentation

- DOC-001. Reconcile the operator, API, MCP, Apple and developer guides with the shipped implementation. Verify paths, command examples, route and tool inventories and the final completion checklist against disposable local state.
