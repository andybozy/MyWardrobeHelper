# Codex Setup

## Current stage

Use `tools/list` to discover the current MCP inputs. For an update, omit unchanged properties, and use JSON null only for a clearable property. A failed tool call includes a structured error and request ID. The [shared contract](V1_CONTRACT.md) and [implementation ledger](../TASKS.md) record the security and media rollout.

For example, call `wardrobe.update_item` with its `item_id` and `"notes": null` to remove its notes while preserving its other fields. Use `wardrobe.move_item` to change its location. Resolve item and location IDs using the matching tools before moving a garment or binding a tag.

This repository has active lifecycle and schema initialization support. The durable workflow files are active now:

- `AGENTS.md` defines repository rules and architecture constraints.
- `TODO.md` contains unfinished top-level sections only.
- `IMPLEMENTED.md` records completed sections in chronological order.

Codex work should follow the section workflow:

1. Read `AGENTS.md`, `TODO.md`, and `IMPLEMENTED.md`.
2. Complete the highest-priority unfinished `SEC-XXX` section.
3. Update code, docs, and tracking files together.
4. Create one git commit per completed top-level section.

## Local wardrobe MCP server

The project now supports two Codex MCP paths:

- authenticated bridge to the running backend on Unix
- standalone STDIO through `mcp serve`

Codex should use the local wardrobe MCP server for live wardrobe state and actions instead of inferring from HTML or source files.

Current live wardrobe operations now also include physical-tag MCP tools for listing, fetching, registering, and resolving tags against local wardrobe state.

For live tag work, prefer the MCP path over guessing from docs or HTML:

- `wardrobe.list_tags`
- `wardrobe.get_tag`
- `wardrobe.register_physical_tag`
- `wardrobe.resolve_physical_tag`

## Choose the right operator path

There are two different item-suggestion workflows in this repository, and they solve different operator problems:

- Local Codex path:
  Use this when you want the smoothest integrated backend workflow and the backend machine already has a working local `codex` CLI login.
- Personal ChatGPT path:
  Use this when you want to conserve backend-side Codex quota or keep the photo-analysis step in your own ChatGPT session, while still letting MyWardrobeHelper validate and normalize the returned fields.

The key boundary:

- Codex is the live operator/tooling path for wardrobe state and actions through MCP.
- Personal ChatGPT is the manual suggestion-generation path for item-photo analysis only.
- The Rust backend remains the source of truth in both cases.

## Project-local Codex config

A repository-scoped example is committed at `.codex/config.toml.example`.

Typical setup:

1. Copy `.codex/config.toml.example` to `.codex/config.toml`
2. Run `cargo run --locked --release -- run`
3. Let Codex attach with `cargo run --quiet --release -- mcp connect --data-dir .data`

Set the `--data-dir` argument in `.codex/config.toml` to the backend data directory. For a custom HTTP base port, add `--port` and that port to `args`. Run Codex as the same local operator as the backend.

What this config does:

- assumes the backend is already running
- attaches Codex to the shared MCP listener instead of starting a second wardrobe process
- keeps the data-directory expectation explicit in the repository config
- avoids hard-coded absolute paths or secrets

The default runtime auto-initializes missing local state and binds to loopback. On Unix, the MCP listener uses the port immediately after the HTTP base port. The bridge and backend authenticate each other with the owner-only credential at `mcp-bridge/credential` under the data directory. [Bridge setup and permissions](MCP.md#recommended-local-workflow)

On other platforms, start the HTTP server with `run` and configure Codex for standalone STDIO by using the following `args` line with `command = "cargo"`. Replace `.data` with the actual backend data directory when using a custom location.

```toml
args = ["run", "--locked", "--quiet", "--release", "--", "--data-dir", ".data", "mcp", "serve"]
```

## Local codex binary integration

Install a compatible `codex` binary on the backend operator’s `PATH` and sign in to the intended model provider. Use `codex login status` from the backend account to check its session. The personal ChatGPT import works independently of this login.

The backend validates one JPEG or PNG of up to 20 MiB, passes its private copy and the suggestion schema to the local Codex executable, and validates the structured reply. The MCP and HTTP analysis paths apply the same file policy.

## Personal ChatGPT fallback

If you want to avoid using the backend machine's local Codex quota for item-photo analysis, the project now also supports a manual personal-ChatGPT path.

Current workflow:

1. Copy the reusable bootstrap prompt from the browser item form or from `GET /api/v1/items/suggestion-bootstrap`.
2. Paste that prompt into your own ChatGPT chat once.
3. Upload one item photo there.
4. Paste the returned `MWH_ITEM_SUGGESTION_V1` JSON back into the browser item form or the Apple create-item flow.
5. Let the backend validate and normalize the pasted payload before you save the item.

What the user actually chooses between:

- Choose backend-side Codex when:
  - you want the fewest manual steps
  - you are already operating from the trusted backend machine
  - local Codex quota/cost is acceptable
- Choose personal ChatGPT when:
  - you want to spend your own ChatGPT quota instead of backend-side Codex quota
  - you are comfortable with a copy/paste handoff
  - you still want MyWardrobeHelper to validate the structured result before it becomes wardrobe data

Tradeoffs:

- Convenience:
  backend-side Codex is more direct; personal ChatGPT adds a manual handoff
- Quota/cost:
  personal ChatGPT can reduce backend-side Codex usage
- Privacy boundary:
  both paths send the image to an LLM, but the operator chooses whether that happens through the local backend's Codex login or through their own ChatGPT account
- Validation:
  both paths still converge through the backend's shared suggestion model before the item form is saved

This keeps the backend as the source of truth for parsing and field normalization while reducing dependence on the backend-side local `codex` login for every item.

## Photo analysis runtime

The backend copies the selected JPEG or PNG into a private workspace for each request. The Codex process sends that photo and the wardrobe prompt to the configured model service using the backend operator’s login. Text embedded in the image is treated as image content. Review the suggested fields before saving an item.

The backend checks that the installed Codex CLI accepts the required command options. Its named permissions profile gives model-operated tools read-only access to the staged directory and required runtime files, and disables command networking. For this run the CLI skips ordinary personal configuration and project instructions. Personal integrations, command tools and hosted search are disabled. The Codex process still needs its operator login and connectivity to the model provider. The profile was verified locally with Codex CLI 0.174.0. [Codex permission profiles](https://developers.openai.com/codex/permissions)

System or organization-managed Codex settings can take precedence over command-line settings. Run the analyzer on a trusted host whose administrators permit the restricted profile and exclude additional integrations from the analysis account.

On macOS, with Codex CLI installed, this optional test exercises the permissions profile using temporary synthetic files and an empty login directory. It verifies the staged file can be read, a sibling is protected, and a model-operated command cannot connect to a listening loopback socket. It does not submit a photo to a model.

```bash
cargo test --locked --all-features --lib infra::codex_item_analyzer::policy::tests::native_codex_enforces_analysis_profile -- --ignored --exact
```

Two requests can run per backend process. After 60 seconds the backend terminates the child process group and releases its private files. The backend also cleans finished and interrupted workspaces and retries stale cleanup when it starts. Run `mywardrobehelper doctor` on the backend computer to check CLI readiness. The ordinary browser status page reads the wardrobe database. [API errors and limits](API.md#media-upload-and-download)

If upgrading Codex makes analysis unavailable, use manual import while restoring a compatible CLI. To roll back the backend analysis change, stop the server normally, check that its analyzer has exited and restore the previous backend binary. This change uses the existing wardrobe database schema. [Temporary file recovery](STORAGE.md#temporary-photo-analysis-files)

## Manual development workflow

- Run backend checks with `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, and `cargo test --locked --all-features`.
- Start the full local stack with `cargo run --release`.
- Initialize local runtime state explicitly with `cargo run -- init` when you want migrations without starting the server.
- Validate the local runtime state with `cargo run -- doctor`.
- Inspect the local browser UI with `cargo run -- serve`.
- Smoke the standalone MCP transport with `cargo run -- mcp serve`.
- Attach a client to the shared MCP listener with `cargo run -- mcp connect`.
- Create a structured JSON export with `cargo run -- export`. [SQLite backup and export](BACKUP.md)
- Create a SQLite backup with `cargo run -- backup`.
- Summarize recent backend problems with `cargo run -- logs recent`.
- Inspect the current command surface with `cargo run -- help`.
- Inspect backend and MCP runtime behavior with `.data/logs/operations.log` and `.data/logs/audit.log`.
- Normal local startup now applies pending migrations automatically on an existing initialized data directory; re-run `cargo run -- init` only when you want an explicit bootstrap/migration pass without starting the server.
- Review the next planned milestones in `TODO.md`.
