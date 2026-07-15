# Project audit

- Audit date: 2026-07-15
- Original branch: `main`
- Starting commit: `52d5920c5dc21fb6b5a1eeb2e5885e50e488a470`
- Integration branch: `completion/integration`, created from the starting commit while preserving the audit working tree
- Repository state audited: the earlier source-baseline inspection began 22 commits ahead of `origin/main` with a clean tree; Prompt 1 validation began with only the existing audit documents modified/untracked, and branch creation preserved them
- Scope: Rust server, web UI, JSON API, MCP transport, SQLite/media persistence, shared SwiftUI Apple target, build/test/release tooling, documentation, and repository history
- Production changes made by this audit: none

## Executive verdict

The Rust application is substantial rather than a scaffold: it initializes a three-migration SQLite database, serves the HTML and JSON surfaces, exposes 26 MCP tools, performs core wardrobe operations, and passes all 85 existing Rust tests. The iOS configuration also compiles in Debug and Release. That is a useful baseline, but it is not a completion baseline.

Three issues define the critical path:

1. The LAN API and server-rendered mutation routes have no effective authorization boundary. The implemented pairing/session objects are not consulted by ordinary API operations, and opening a session proves possession of certificate text rather than its private key. Pairing approvals, device/session inventory, and device credentials are themselves reachable through unauthenticated routes.
2. The JSON/OpenAPI/Swift contract is not stable. Explicit JSON `null` cannot clear optional values, the advertised media workflow fails just above Axum's implicit 2 MiB multipart limit, error semantics are inconsistent, and the photo-suggestion OpenAPI schema has drifted from the domain and Swift models.
3. There is no functioning macOS client baseline. The only Apple target advertises native macOS support, but its macOS build fails on unconditional `UIKit` imports; its loopback validation and sandbox settings would still prevent normal Mac-to-local-server networking after that compile error is removed.

The repository also lacks CI, Apple test targets, release configuration, dependency/security automation, and a reproducible toolchain policy. `cargo clippy -- -D warnings` currently fails with three diagnostics, so the documented Rust definition of done is red even though tests pass.

`EXECUTION_PLAN.md` orders the work so that gates, platform scope, security semantics, PATCH/error/media contracts, and contract fixtures are fixed before iOS and macOS development splits into parallel worktrees. `TASKS.md` is the granular evidence ledger.

## Audit method

Independent read-heavy passes covered:

- server architecture, persistence, authentication, API/MCP/web handlers, configuration, background work, and security;
- iOS architecture, navigation, state, networking, persistence, feature coverage, and tests;
- native macOS compilation, platform behavior, networking, sandboxing, persistence, and tests;
- shared data models, serialization, OpenAPI compatibility, error handling, and cross-client assumptions;
- Cargo/Xcode build systems, dependencies, CI, release settings, documentation, history, stubs, ignored tests, and dead code.

The results were reconciled against live commands, handler/service/repository control flow, migrations, Swift consumers, generated build artifacts, documentation, `IMPLEMENTED.md`, and recent commit history. Searches for TODO-like text were used only as an index; no completion judgment rests on comments alone.

All runtime checks used throwaway directories under `/tmp`. The ignored `.data` contents were not opened or mutated. No production service, credential, deployment, destructive migration, dependency upgrade, or user-data deletion was used.

## Architecture map

```text
                                 one Rust process
                         src/main.rs -> src/cli.rs
                                      |
                +---------------------+---------------------+
                |                                           |
        Axum HTTP listener                          TCP MCP listener
          src/web/mod.rs                             src/mcp/mod.rs
                |                                           |
        +-------+--------+                                  |
        |                |                                  |
 server-rendered HTML   /api/v1 JSON -----------------------+
 templates/ + assets/   src/api/mod.rs
        |                |
        +----------------+-------------------+
                                             |
                                  WardrobeService
                                  src/services/mod.rs
                                             |
                  +--------------------------+------------------------+
                  |                           |                        |
          SqliteRepository          MediaStorage / Codex     trusted-device CA
        src/repositories/             src/infra/                 src/infra/
                  |                           |                        |
       migrations/ + SQLite           media/items/             certs/ + tables

 shared SwiftUI target (iOS builds; native macOS currently fails)
 ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
       | ConnectionViewModel owns connection/pairing/session state
       | ItemsViewModel and TagsViewModel create separate APIClient values
       +---------------- ordinary HTTP JSON ----------------> /api/v1
```

### Runtime entrypoints

- `src/main.rs` starts the CLI in `src/cli.rs`.
- With no command, `run` initializes missing storage, changes the default host to LAN mode when no host override exists, then runs HTTP and MCP concurrently.
- `serve` runs the HTTP surface; `mcp serve` runs standalone MCP; `mcp connect` validates a running TCP MCP server.
- `src/app/mod.rs` owns the external data layout, initialization, migrations, doctor checks, backup, and export.
- `src/config.rs` merges CLI, environment, and working-directory defaults.
- `src/services/mod.rs` is the intended single business-rule layer used by web, API, and MCP handlers.
- `src/repositories/sqlite.rs` opens SQLite connections per operation. The database enables foreign keys and WAL mode; only some multi-step operations use explicit transactions.
- Configuration precedence is CLI override, then `MYWARDROBEHELPER_*` environment, then defaults: `127.0.0.1:8787`, `.data`, and info logging. The no-command `run` path deliberately changes the host default to `0.0.0.0`; LAN URL discovery uses an undocumented UDP route probe to `8.8.8.8:80`.
- `run` joins the long-lived HTTP and TCP MCP listeners. There is no durable background queue or scheduler; work is request/connection scoped apart from blocking/child-process photo analysis and the Apple client's in-process heartbeat timer.
- Photo analysis has no server-side timeout or concurrency cap, and its scratch inputs/results are not cleaned. `/status` also reruns doctor/Codex-login inspection per request.

### Persistence and mutable state

- Structured state: SQLite database, schema migrations `0001` through `0003`.
- Media: filesystem files under the configured data root with metadata in SQLite.
- Trusted-device authority: locally generated CA/device material plus database rows.
- Logs, backups, and exports: external data-root subdirectories.
- Apple connection profile: `UserDefaults`; trusted bundle: Keychain. Wardrobe records are intentionally server-owned and held only as in-memory client view state.

### Current user-visible surfaces

- Web: server-rendered item, location, trip, media, photo-analysis, status, and inspection flows. Tag and pairing operations are API/iOS surfaces, not HTML routes.
- JSON API: health/server info; item, location, trip, tag, media, suggestion, pairing, trusted-device, and session routes.
- MCP: 26 discovered tools backed by the same service layer.
- iOS: Connection, Items, and Tags tabs; item create/edit/delete, rich metadata, media upload/delete, both suggestion workflows, manual tag resolution, and pairing/session UI.
- macOS: no separate target or directory. The shared target declares `macosx`, but does not compile for macOS and has no documented Mac behavior or release flow.
- Apple compilation uses Xcode/Swift 6.3.3 tooling but the target's language mode remains `SWIFT_VERSION = 5.0` with several upcoming-feature flags; this mixed baseline must be intentional in the support policy.

## Reproducible baseline

The baseline environment was Rust 1.95.0 stable, Cargo 1.95.0, Xcode 26.6 build 17F113, Swift 6.3.3, iOS Simulator runtime 26.5, and SQLite 3.51.0.

| Area | Probe summary; exact commands follow | Exit | Result |
|---|---|---:|---|
| Git | `git status --short --branch` | 0 | Earlier source baseline clean at audit start; Prompt 1 preflight contained only audit-document edits; `main...origin/main [ahead 22]` |
| Cargo graph | `cargo metadata --no-deps --format-version 1` | 0 | One package with library, binary, and one integration-test target |
| Formatting | `cargo fmt --all -- --check` | 0 | Pass |
| Lint | `cargo clippy --all-targets --all-features -- -D warnings` | 101 | Three errors in `src/services/mod.rs`: redundant closure and two consecutive `replace` calls |
| Rust tests | `cargo test --all-features` | 0 | 83 unit + 2 integration = 85 passed; 0 failed or ignored; 0 doc tests |
| Release build | `cargo build --release --all-features` | 0 | Pass |
| CLI discovery | `cargo run -- help` | 0 | Help rendered |
| Fresh init | Throwaway `init` sequence | 0 | Three migrations; expected layout/tables |
| Doctor | Throwaway `doctor` sequence | 0 | Pass on this machine, including environment-dependent Codex login check |
| SQLite validation | Migration count plus `integrity_check`/`foreign_key_check` on throwaway database and backup | 0 | 3/3 migrations, integrity `ok`, no FK violations, backup integrity `ok` |
| HTTP smoke | Loopback server plus curl | 0 | `/`, `/api/v1/health`, and `/api/v1/server-info` returned 200 |
| MCP smoke | JSON-RPC initialize/list over standalone MCP | 0 | Protocol `2025-06-18`; 26 tools |
| Combined runtime | Loopback `run` plus `mcp connect` | 0 | HTTP health and the TCP MCP bridge connection succeeded |
| Backup/export/logs | Throwaway `backup`, `export`, and `logs recent` | 0 | Commands succeeded; backup reports that media is excluded |
| OpenAPI syntax | `jq empty openapi/openapi.json` | 0 | Valid JSON; semantic drift remains |
| Xcode discovery | `xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -list -json` | 0 | One target/scheme, `MyWardrobeHelperiOS`; Debug and Release |
| Destinations | Project and nested workspace with `-showdestinations` | 0 | iOS device/simulators and native macOS; Xcode also warns supported platforms are empty for buildables |
| Project syntax | `plutil -lint ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj` | 0 | Pass |
| Workspace XML | `xmllint --noout ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace/contents.xcworkspacedata` | 0 | Pass |
| Swift fallback | Simulator SDK `swiftc -typecheck` over all target `.swift` files | 0 | Pass for `arm64-apple-ios26.5-simulator` |
| iOS Debug | Unsigned generic-simulator build | 0 | Build succeeded; only App Intents metadata-skip warning |
| iOS Release | Equivalent unsigned simulator and generic-device Release builds | 0 | Pass |
| Strict Swift concurrency probe | Build with complete strict-concurrency diagnostics enabled | 0 | No diagnostics in the current source set |
| iOS static analysis | Unsigned simulator `xcodebuild analyze` | 0 | Pass; destination warning remains |
| iOS tests | Concrete iPhone 17 Pro / iOS 26.5 test action | 66 | Scheme is not configured for the test action; no test target exists |
| macOS tests | Generic native-macOS test action | 66 | Same missing test action; this is a repository defect, not an SDK blocker |
| macOS Debug | Unsigned generic-macOS build | 65 | Unconditional `UIKit` imports in `ConnectionViewModel.swift` and `CreateItemView.swift` |
| macOS Release | Equivalent unsigned Release build | 65 | Same platform-boundary failure |
| macOS static analysis | Unsigned native `xcodebuild analyze` | 65 | Same `UIKit` module dependency failure |
| Dependency dry run | `cargo update --dry-run` | 0 | Would update 39 lock-compatible packages; lockfile unchanged |

### Exact command record

Unless a block says otherwise, the working directory was `/Users/andreabozzato/PycharmProjects/MyWardrobeHelper`. Exit codes below are from 2026-07-15 on the starting commit plus documentation-only audit changes; no production source changed.

Repository/tool discovery:

```bash
git status --short
git branch --show-current
git rev-parse HEAD
git diff --stat
git diff --check
rustc --version
cargo --version
xcodebuild -version
xcrun swift --version
sqlite3 --version
cargo metadata --no-deps --format-version 1
find . \( -name '*.xcworkspace' -o -name '*.xcodeproj' \) -print
find . -maxdepth 5 \( -name 'Makefile' -o -name 'Justfile' -o -name 'Taskfile.yml' -o -name 'Package.swift' -o -name 'Package.resolved' -o -name '*.xctestplan' -o -name '.swiftlint.yml' -o -name '.swiftformat' -o -name 'Dockerfile*' -o -path './.github/workflows/*' -o -name 'deny.toml' -o -name 'rust-toolchain*' \) -print
git log --oneline --decorate -n 12
git log --oneline -- TODO.md IMPLEMENTED.md
```

Results: all exited 0. Original branch `main`; starting SHA `52d5920c5dc21fb6b5a1eeb2e5885e50e488a470`. Prompt 1 preflight listed modified `AGENTS.md` plus untracked audit/plan/scoped-instruction files; `git switch -c completion/integration` exited 0 and preserved them. Tool versions were Rust/Cargo 1.95.0, Xcode 26.6 build 17F113, Swift 6.3.3, and SQLite 3.51.0. Discovery found one project and its nested workspace, no CI workflow/Docker/task runner/Swift package/test plan/Swift lint-format/toolchain-policy file, and history through SEC-044.

Rust gates:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release --all-features
cargo run -- help
cargo update --dry-run
cargo tree --duplicates
jq empty openapi/openapi.json
```

Results: format, tests, Release build, help, dependency dry run, tree inspection, and OpenAPI syntax exited 0. Tests reported 85 passed, 0 failed/ignored. Clippy exited 101 with exactly three denied warnings in `src/services/mod.rs`. The dependency dry run proposed 39 compatible lock changes; no file changed.

Fresh CLI/storage smoke:

```bash
audit_root="$(mktemp -d /tmp/mywardrobehelper-audit.XXXXXX)"
cargo run -- --data-dir "$audit_root/data" init
cargo run -- --data-dir "$audit_root/data" doctor
cargo run -- --data-dir "$audit_root/data" backup
cargo run -- --data-dir "$audit_root/data" export
cargo run -- --data-dir "$audit_root/data" logs recent
rm -rf "$audit_root"
```

Result: every command exited 0. Init applied three migrations; doctor passed on this machine, including its environment-dependent local Codex-login probe; backup explicitly reported `Media backup included: false`; export/log inspection was clean.

Standalone MCP initialization and tool discovery:

```bash
(
  set -euo pipefail
  audit_root="$(mktemp -d /tmp/mwh-mcp-check.XXXXXX)"
  trap 'rm -rf "$audit_root"' EXIT INT TERM
  cargo run --locked --quiet -- --data-dir "$audit_root/data" init >/dev/null
  responses="$(
    printf '%s\n' \
      '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"audit","version":"1"}}}' \
      '{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}' \
      '{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' |
      cargo run --locked --quiet -- --data-dir "$audit_root/data" mcp serve
  )"
  printf '%s\n' "$responses" | jq -s -e '
    any(.[]; .id == 1 and .result.protocolVersion == "2025-06-18")
    and any(.[]; .id == 2 and (.result.tools | length) == 26)
  ' >/dev/null
  printf 'protocol=2025-06-18 tool_count=26\n'
)
```

Result: exit 0, protocol `2025-06-18`, 26 tools. An earlier audit wrapper used zsh's read-only variable name `status` and exited 1 after the MCP responses had succeeded; the fail-fast asserted wrapper above is the recorded evidence and changed no repository/data state.

Combined loopback runtime/MCP bridge:

```bash
(
  set -euo pipefail
  runtime_root="$(mktemp -d /tmp/mwh-run-check.XXXXXX)"
  runtime_pid=''
  cleanup() {
    if [ -n "$runtime_pid" ]; then kill "$runtime_pid" 2>/dev/null || true; wait "$runtime_pid" 2>/dev/null || true; fi
    rm -rf "$runtime_root"
  }
  trap cleanup EXIT INT TERM
  cargo run --locked --quiet -- --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18789 run >"$runtime_root/run.log" 2>&1 &
  runtime_pid=$!
  ready=1
  for attempt in 1 2 3 4 5 6 7 8 9 10; do
    if curl --fail --silent http://127.0.0.1:18789/api/v1/health 2>/dev/null | jq -e '.status == "ok"' >/dev/null; then ready=0; break; fi
    sleep 1
  done
  test "$ready" -eq 0
  test "$(curl --silent --show-error -o /dev/null -w '%{http_code}' http://127.0.0.1:18789/)" = 200
  test "$(curl --silent --show-error -o /dev/null -w '%{http_code}' http://127.0.0.1:18789/api/v1/server-info)" = 200
  responses="$(
    printf '%s\n' \
      '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"audit","version":"1"}}}' \
      '{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}' \
      '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"wardrobe.health","arguments":{}}}' |
      cargo run --locked --quiet -- --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18789 mcp connect
  )"
  printf '%s\n' "$responses" | jq -s -e '
    any(.[]; .id == 1 and .result.protocolVersion == "2025-06-18")
    and any(.[]; .id == 2 and .result.structuredContent.status == "ok")
  ' >/dev/null
)
```

Result: exit 0; `/`, `/api/v1/health`, and `/api/v1/server-info` returned 200, the TCP MCP bridge initialized protocol `2025-06-18`, and `wardrobe.health` returned structured status `ok`. The in-app browser controller returned `Browser is not available: iab`, so DOM/form/accessibility smoke was environmentally blocked.

Apple discovery and syntax:

```bash
xcodebuild -list -json -workspace ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace
xcodebuild -list -json -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
xcrun simctl list devices available
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -showdestinations
plutil -lint ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj
xmllint --noout ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace/contents.xcworkspacedata
sdk_path="$(xcrun --sdk iphonesimulator --show-sdk-path)"
find ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS -name '*.swift' -print0 | xargs -0 xcrun swiftc -typecheck -sdk "$sdk_path" -target arm64-apple-ios26.5-simulator
```

Results: all exited 0. Project/target/scheme: `MyWardrobeHelperiOS`; configurations: Debug/Release. Available destinations included native macOS, physical iOS, and iOS 26.5 simulators including iPhone 17 Pro. Xcode emitted `IDERunDestination: Supported platforms for the buildables in the current scheme is empty.` visionOS 26.5 was not installed.

Apple builds and tests:

```bash
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=iOS Simulator' -derivedDataPath /tmp/mwh-audit-ios-debug CODE_SIGNING_ALLOWED=NO build
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath /tmp/mwh-audit-ios-release-simulator CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Release -destination 'generic/platform=iOS' -derivedDataPath /tmp/mwh-audit-ios-release-device CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=iOS Simulator' -derivedDataPath /tmp/mwh-audit-ios-concurrency CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO SWIFT_STRICT_CONCURRENCY=complete OTHER_SWIFT_FLAGS='$(inherited) -warn-concurrency' build
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=iOS Simulator,name=iPhone 17 Pro,OS=26.5' -derivedDataPath /tmp/mwh-audit-ios-test CODE_SIGNING_ALLOWED=NO test
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/mwh-audit-macos-test CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO test
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/mwh-audit-macos-debug CODE_SIGNING_ALLOWED=NO build
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Release -destination 'generic/platform=macOS' -derivedDataPath /tmp/mwh-audit-macos-release CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
```

Results: iOS Debug/Release and strict-concurrency builds exited 0. The repeated warnings were the empty-supported-platforms diagnostic and harmless App Intents metadata skip. Both iOS and macOS test commands exited 66 because the scheme has no test action. macOS Debug/Release exited 65 because unconditional UIKit imports cannot compile natively.

Built-product inspection:

```bash
info=/tmp/mwh-audit-ios-release-device/Build/Products/Release-iphoneos/MyWardrobeHelperiOS.app/Info.plist
plutil -p "$info"
find /tmp/mwh-audit-ios-release-device/Build/Products/Release-iphoneos/MyWardrobeHelperiOS.app -name Assets.car -print
```

Result: `plutil` exited 0; the Info.plist contained local-network/photo/NFC usage descriptions but no `NSAppTransportSecurity`. `find` exited 0 with no `Assets.car` output.

Permission metadata only (no file contents were read):

```bash
stat -f '%Sp %N' .data .data/certs .data/certs/ca-key.pem .data/wardrobe.sqlite3 .data/logs .data/logs/operations.log
```

Result: exit 0; directories were `drwxr-xr-x` and the CA key, database, and operations log were `-rw-r--r--`. This inspected only names/modes and did not mutate or disclose wardrobe/key contents.

Unavailable optional audit tools were probed with their normal version/subcommand invocations. `cargo audit`, `cargo deny`, `cargo llvm-cov`, `cargo nextest`, `cargo outdated`, and `cargo semver-checks` each exited 101 because the subcommand is not installed. `command -v gitleaks trufflehog` exited 1. These are environment/tooling gaps, not evidence of a vulnerability. The fallback tracked-file check was:

```bash
git ls-files | rg '(^|/)(\.env|.*\.pem|.*\.key|.*\.p12|.*\.mobileprovision)$'
git grep -I -l -E '(BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY|AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9_]{20,})' -- . ':(exclude)PROJECT_AUDIT.md' ':(exclude)TASKS.md'
```

The filename scan was empty. The content scan returned only the documented placeholder in `docs/API.md` and a test assertion in `src/services/mod.rs`; no actual tracked key value was identified. This fallback is not history-aware.

### Exact defect reproductions

The following commands use only generated throwaway data and loopback. They are safe to rerun after `cargo build --release --all-features`.

PATCH null and multipart limit:

```bash
(
  set -euo pipefail
  runtime_root="$(mktemp -d /tmp/mwh-contract-check.XXXXXX)"
  server_pid=''
  cleanup() {
    if [ -n "$server_pid" ]; then kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; fi
    rm -rf "$runtime_root"
  }
  trap cleanup EXIT INT TERM
  target/release/mywardrobehelper --data-dir "$runtime_root/data" init >/dev/null 2>&1
  target/release/mywardrobehelper --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18790 serve >"$runtime_root/serve.log" 2>&1 &
  server_pid=$!
  ready=1
  for attempt in 1 2 3 4 5 6 7 8 9 10; do
    if curl --fail --silent http://127.0.0.1:18790/api/v1/health 2>/dev/null; then ready=0; break; fi
    sleep 1
  done
  test "$ready" -eq 0
  item_id="$(curl --fail --silent --show-error -H 'content-type: application/json' -d '{"name":"Audit item","brand":"Before","notes":"Before"}' http://127.0.0.1:18790/api/v1/items | jq -er '.id')"
  patch_result="$(curl --fail --silent --show-error -X PATCH -H 'content-type: application/json' -d '{"brand":null,"notes":null}' "http://127.0.0.1:18790/api/v1/items/$item_id")"
  patch_brand="$(jq -r '.brand' <<<"$patch_result")"
  patch_notes="$(jq -r '.notes' <<<"$patch_result")"
  dd if=/dev/zero of="$runtime_root/small.jpg" bs=100000 count=19 2>/dev/null
  dd if=/dev/zero of="$runtime_root/large.jpg" bs=100000 count=22 2>/dev/null
  small_code="$(curl --silent --show-error -o "$runtime_root/small.json" -w '%{http_code}' -F "file=@$runtime_root/small.jpg;type=image/jpeg" "http://127.0.0.1:18790/api/v1/items/$item_id/media")"
  large_code="$(curl --silent --show-error -o "$runtime_root/large.json" -w '%{http_code}' -F "file=@$runtime_root/large.jpg;type=image/jpeg" "http://127.0.0.1:18790/api/v1/items/$item_id/media")"
  large_error="$(jq -r '.error.code' "$runtime_root/large.json")"
  test "$patch_brand" = Before
  test "$patch_notes" = Before
  test "$small_code" = 201
  test "$large_code" = 400
  test "$large_error" = INVALID_MULTIPART
  printf 'patch_brand=%s patch_notes=%s small_code=%s large_code=%s large_error=%s\n' "$patch_brand" "$patch_notes" "$small_code" "$large_code" "$large_error"
)
```

Observed exit 0 output: `patch_brand=Before patch_notes=Before`, `small_code=201 large_code=400 large_error=INVALID_MULTIPART`. An initial harness attempt omitted `init`, so `serve` correctly exited as not initialized; the corrected command above produced the finding.

Concurrent single-code pairing completion:

```bash
set -euo pipefail
root="$(mktemp -d /tmp/mwh-pairing-race.XXXXXX)"
port=18841
cleanup() { if [[ -n "${server_pid:-}" ]]; then kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; fi; rm -rf "$root"; }
trap cleanup EXIT
target/release/mywardrobehelper --data-dir "$root/data" init >/dev/null 2>&1
target/release/mywardrobehelper --data-dir "$root/data" --host 127.0.0.1 --port "$port" serve >"$root/server.log" 2>&1 &
server_pid=$!
for _ in {1..50}; do if curl -fsS "http://127.0.0.1:$port/api/v1/health" >/dev/null 2>&1; then break; fi; sleep 0.1; done
curl -fsS -X POST "http://127.0.0.1:$port/api/v1/pairing-approvals" -H 'content-type: application/json' --data '{"requested_device_name":"race-audit"}' >"$root/approval.json"
pairing_code="$(jq -r '.pairing_code' "$root/approval.json")"
export port pairing_code
seq 1 16 | xargs -P16 -I{} sh -c 'curl -sS -o /dev/null -w "%{http_code}\n" -X POST "http://127.0.0.1:$port/api/v1/pairing/complete" -H "content-type: application/json" --data "{\"pairing_code\":\"$pairing_code\",\"display_name\":\"race-device-{}\"}"' >"$root/statuses.txt"
success_count="$(grep -c '^201$' "$root/statuses.txt")"
trusted_device_count="$(curl -fsS "http://127.0.0.1:$port/api/v1/trusted-devices" | jq '.devices | length')"
pending_approval_count="$(curl -fsS "http://127.0.0.1:$port/api/v1/pairing-approvals" | jq '[.approvals[] | select(.status == "pending")] | length')"
test "$success_count" -gt 1
test "$trusted_device_count" -eq "$success_count"
test "$pending_approval_count" -eq 0
printf 'completion_statuses '; sort "$root/statuses.txt" | uniq -c | tr '\n' ' '; printf '\ntrusted_device_count %s\npending_approval_count %s\n' "$trusted_device_count" "$pending_approval_count"
```

Observed exit 0: fifteen 201 responses, one 400, `trusted_device_count 15`, `pending_approval_count 0`. The code was not printed and the trap removed all state.

Same-origin active media:

```bash
set -euo pipefail
root="$(mktemp -d /tmp/mwh-media-type.XXXXXX)"
port=18845
cleanup() { if [[ -n "${server_pid:-}" ]]; then kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; fi; rm -rf "$root"; }
trap cleanup EXIT
target/release/mywardrobehelper --data-dir "$root/data" init >/dev/null 2>&1
target/release/mywardrobehelper --data-dir "$root/data" --host 127.0.0.1 --port "$port" serve >"$root/server.log" 2>&1 &
server_pid=$!
for _ in {1..50}; do if curl -fsS "http://127.0.0.1:$port/api/v1/health" >/dev/null 2>&1; then break; fi; sleep 0.1; done
curl -fsS -X POST "http://127.0.0.1:$port/api/v1/items" -H 'content-type: application/json' --data '{"name":"media-type-audit"}' >"$root/item.json"
item_id="$(jq -r '.id' "$root/item.json")"
printf '<!doctype html><title>media type audit</title>' | curl -fsS -X POST "http://127.0.0.1:$port/api/v1/items/$item_id/media" -F 'file=@-;filename=payload.html;type=image/jpeg' >"$root/upload.json"
relative_path="$(jq -r '.media[0].relative_file_path' "$root/upload.json")"
stored_suffix="${relative_path##*.}"
recorded_mime="$(jq -r '.media[0].mime_type' "$root/upload.json")"
curl -fsS -D "$root/headers.txt" -o /dev/null "http://127.0.0.1:$port/$relative_path"
served_content_type="$(awk 'tolower($1) == "content-type:" { gsub(/\r/, "", $2); print $2 }' "$root/headers.txt")"
test "$stored_suffix" = html
test "$recorded_mime" = image/jpeg
test "$served_content_type" = text/html
printf 'stored_path_suffix %s\nrecorded_mime %s\nserved_content_type %s\n' "$stored_suffix" "$recorded_mime" "$served_content_type"
```

Observed exit 0: `stored_path_suffix html`, `recorded_mime image/jpeg`, `served_content_type text/html`.

`cargo audit`, `cargo deny`, `cargo llvm-cov`, `cargo nextest`, `cargo outdated`, and `cargo semver-checks` are not installed in the audited environment. Neither `gitleaks` nor `trufflehog` is available. A narrow tracked-file name/content check found no committed credential artifact; it is not a substitute for a history-aware secret scanner.

Interactive in-app-browser smoke testing was attempted after the HTTP curl probes, but the browser controller reported that the in-app browser was unavailable. DOM navigation, forms, accessibility, and rendered-layout behavior therefore remain unverified environmental gaps rather than passing checks.

## Architectural and security blockers

### SEC-B01 — Trusted-device state does not authorize application data

Classification: Verified by control-flow inspection. Severity: P0. Evidence: `src/api/mod.rs::router`, `src/web/mod.rs::router`, `src/services/mod.rs::open_device_session`.

All normal item/location/trip/tag/media/suggestion handlers are callable without a trusted device or session token. Web form mutations likewise have no authentication or CSRF guard. `run` defaults to LAN binding when no explicit host is configured, so the missing boundary is material on the intended local-network path, not merely a theoretical public-internet concern.

The current session token is used only for heartbeat. Closing a session does not require that token, and forgetting a server in the Apple client clears local Keychain state without revoking the backend device. This architecture cannot yet support the documented claim that a paired device is trusted for application access.

Required direction: freeze an authorization matrix first, keep health and the minimum operator pairing bootstrap deliberately scoped, require authenticated session context for protected JSON operations, protect web mutations, and add negative tests. The plan does not assume internet exposure or a multi-user account system.

### SEC-B02 — Pairing/session proof is replayable certificate text

Classification: Verified by control-flow inspection. Severity: P0. Evidence: `src/services/mod.rs::complete_pairing`, `open_device_session`, and Apple `Networking/APIClient.swift`.

The backend generates a device private key, returns it through an ordinary plaintext HTTP pairing response, and the iOS app stores it in Keychain. Session opening then accepts `device_id` plus a certificate PEM and checks only the certificate-text fingerprint. It does not require a signature or any other proof that the caller holds the private key. Session bearers and wardrobe data also travel over HTTP; the Apple client neither authenticates/pins the server with the returned CA nor uses the device key for normal requests. A passive or active LAN peer can therefore capture or alter enrollment/session traffic even after a proof-of-possession step is added.

The API also exposes pairing-approval listing/creation, trusted-device listing/details, and session listing without an authorization boundary. The iOS client creates its own approval and immediately receives the six-character code, while documentation describes operator-initiated approval. No failed-attempt throttling/rate limit was found.

Full mutual TLS and on-device key generation are explicitly documented as possible future hardening, so they are not silently promoted to required behavior by this audit. M1 must nevertheless decide the LAN threat boundary and provide server authentication/confidentiality or an equivalent per-request confidential anti-replay design when hostile LAN peers are in scope. If that cannot be completed compatibly, the conservative interim is loopback-only operation with an explicit risk statement, not a claim that bearer sessions make plaintext LAN safe.

### SEC-B03 — LAN web mutations have no CSRF defense

Classification: Verified by route/form inspection. Severity: P0. Evidence: mutation forms in `templates/`, handlers in `src/web/mod.rs`, router middleware limited to request logging.

An authenticated design alone will not fix cross-site form submission if browser credentials are added later. The contract milestone must choose and test a CSRF mechanism, safe cookie attributes if cookies are used, origin behavior, and security headers. Until then, the server-rendered mutation surface is not safe to expose as a trusted LAN management console.

### SEC-B04 — Sensitive local files inherit permissive modes

Classification: Verified in source and reproduced by filesystem metadata inspection. Severity: P0 for the CA private key; P1 for other wardrobe data. Evidence: `src/infra/trusted_device_authority.rs` uses ordinary `fs::write`; audit metadata showed the data tree/certs/logs at `0755` and key/database/log files at `0644` on this machine.

Another local account may read the CA private key, wardrobe database, logs, media, exports/backups, and Codex scratch data depending on parent-directory access and umask. Initialization and each writer must explicitly enforce private directory/file modes on Unix, preserve safe existing ownership, and diagnose insecure existing installations without deleting or rewriting user data automatically.

### SEC-B05 — Internal filesystem paths are exposed

Classification: Verified in handlers/templates and live server-info response. Severity: P1. Evidence: `src/api/mod.rs::server_info_handler`, Swift server-info display.

`/api/v1/server-info` returns absolute data-root and database paths. Server-rendered `/` and `/status` also expose path/operational information. Once clients can reach these endpoints, this leaks local account and layout information without enabling a necessary wardrobe operation. Redact or move operator-only fields behind the chosen local administration boundary.

### SEC-B06 — Untrusted media metadata becomes same-origin active content

Classification: Reproduced. Severity: P0. Evidence: `src/api/mod.rs::upload_item_media_handler`, `src/services/mod.rs::attach_item_media`, `src/infra/media_storage.rs::store_item_media`, and `src/web/mod.rs::media_file_handler`.

A throwaway upload containing harmless HTML bytes, filename `payload.html`, and multipart type `image/jpeg` returned 201. The database recorded `image/jpeg`, storage preserved a `.html` extension from the untrusted filename, and the media GET served it as `text/html` on the application origin. With current anonymous upload/read this is already an active-content exposure; after browser authentication it becomes a stored same-origin script/XSS boundary.

Required work must verify content against an allowlist, derive a coherent safe extension/type, stream responses, define Range behavior for video, and apply `X-Content-Type-Options: nosniff` plus a CSP/content-disposition policy. Merely trusting either multipart MIME or filename is insufficient.

## Reproducible functional defects

### DEF-001 — Explicit `null` cannot clear optional fields

Classification: Reproduced. Severity: P0 contract defect.

Reproduction on a throwaway server:

1. Create an item with `brand` and `notes` populated.
2. `PATCH /api/v1/items/{id}` with `{"brand":null,"notes":null}`.
3. The response retains both original values.

Rust update DTOs use `Option<T>` and merge with `.or(existing)`, so absent and explicit `null` deserialize identically. Swift synthesized encoders also omit nil properties, so clients have no clearing representation. The same shape affects other optional item fields and equivalent trip/tag/MCP updates. OpenAPI marks optional values nullable, which currently promises behavior the implementation cannot express.

### DEF-002 — Normal camera-sized uploads cross an undocumented 2 MiB limit

Classification: Reproduced. Severity: P0 product/contract defect.

Reproduction on a throwaway server:

- 1,900,000-byte `image/jpeg`: HTTP 201.
- 2,200,000-byte `image/jpeg`: HTTP 400 with code `INVALID_MULTIPART` and message `Uploaded media bytes could not be read`.

No explicit body-limit policy is configured, so Axum's multipart default is governing behavior. The UI and client advertise photo and video uploads. The Swift client also reads selected files into memory, builds complete multipart bodies in memory, and may process several selections together. Required work must define an explicit photo/video policy, return a stable size/media error (normally 413 for request size), and bound memory on both sides.

### DEF-003 — Native macOS build fails

Classification: Reproduced. Severity: P0 because this audit's requested scope includes a macOS client.

`xcodebuild` exits 65 because `ConnectionViewModel.swift` and `CreateItemView.swift` unconditionally import `UIKit`. Even after conditional imports, `APIClient.validateConnectionTarget` treats every non-simulator target as a physical iPhone and rejects loopback; UIKit-specific device-name and clipboard calls need platform adapters; the macOS sandbox lacks an outgoing-network entitlement; identifiers and transport labels are iOS-specific.

### DEF-004 — Required Clippy gate is red

Classification: Reproduced. Severity: P0 baseline defect.

`cargo clippy --all-targets --all-features -- -D warnings` exits 101 for a redundant closure and two collapsible chained replacements in `src/services/mod.rs`. The fixes are mechanical but must be the first code change so subsequent failures are attributable to the work under test.

### DEF-005 — Apple scheme cannot run tests

Classification: Reproduced. Severity: P0 tooling defect.

`xcodebuild test` exits 66 before compilation because no test action/target exists. There are no unit, integration, UI, serialization-fixture, or navigation tests for either claimed Apple platform.

### DEF-006 — One pairing approval creates many trusted devices concurrently

Classification: Reproduced. Severity: P0 authentication defect.

Using one throwaway approval code, 16 concurrent `POST /api/v1/pairing/complete` requests returned fifteen HTTP 201 responses and one 400, creating 15 trusted devices; the approval then showed no longer pending. `WardrobeService::complete_pairing` reads the approval, creates a device, and consumes the approval through separate repository connections. `consume_pairing_approval` updates by ID without a pending predicate and ignores affected rows.

Pairing consumption must be one atomic compare-and-consume transaction with at most one issued device, including under concurrency. Expiry, reuse, and bounded failed-attempt behavior require negative tests.

## Incomplete required behavior and correctness gaps

### Contracts and compatibility

- [Verified] Photo suggestion models have drifted: Rust domain and Swift include richer lifecycle/acquisition fields that the OpenAPI suggestion schema omits.
- [Verified] No generated-code or fixture-based check proves that Rust JSON, OpenAPI, MCP schemas, and Swift Codable models remain compatible.
- [Verified] Apple error handling discards stable server error codes, details, and request correlation. Several screens infer remediation from English message substrings.
- [Verified] There is no compatibility/version negotiation beyond the `/api/v1` path and no documented rule for additive versus breaking changes.
- [Verified] `docs/API.md` has malformed/stale session/tag material, omits some current tag behavior, and includes machine-local links.

### Server correctness and persistence

- [Verified] Item `current_location_id` and location `parent_id` are not consistently prevalidated. SQLite foreign-key failures can become generic HTTP 500 responses instead of stable validation/not-found errors.
- [Verified] Item lifecycle date validation checks only `YYYY-MM-DD` shape, so impossible dates are accepted; trip start/end values have no equivalent format/calendar/order validation.
- [Verified] Trip-item update/delete and device-session close paths ignore affected-row counts. A missing or mismatched nested resource can report success or surface an unrelated repository error.
- [Verified] Media upload writes the file before inserting metadata; deletion removes database state before file deletion; multi-file requests can partially succeed. Failure compensation and idempotency are undefined.
- [Verified] Media GET reads the complete file into memory and does not implement Range/206, so advertised videos are unbounded and cannot seek normally.
- [Verified] Codex photo analysis has no timeout/concurrency cap or scratch cleanup. Before authorization is fixed the endpoint can anonymously launch quota-consuming child processes; even afterward, untrusted image input, inherited environment, prompt injection, cancellation, and child reaping require an explicit threat/test boundary.
- [Verified] Expected web handler failures generally collapse to a bare 500; internal API database/I/O/configuration causes are converted to generic client errors without a sanitized request-correlated root-cause log, making failures difficult to diagnose safely.
- [Inferred risk; negative repro] Backup copies a live SQLite database with `fs::copy`; export reads multiple entities using independent connections. A simple idle/concurrent-server probe produced an intact one-item backup with no WAL file, so corruption was not reproduced. Snapshot consistency under a concurrent write remains unproven and needs an SQLite backup/snapshot test rather than a claim that it already fails.
- [Verified] Logging already rotates at 5 MiB with three files and recursively redacts recognized sensitive keys. Remaining risks are permissive file modes, intentional path/wardrobe metadata, secrets embedded in free text that key-based redaction misses, swallowed logger-write errors, and no age/operator-deletion policy.

### iOS behavior

- [Verified] Item list state is not refreshed reliably after editing in the detail flow.
- [Verified] Item-detail loading fetches the item and then its media inside one `do`; a media request failure discards a successfully loaded item.
- [Verified] Changing the base-URL text can trigger connection work before the profile is saved. Normalization accepts schemes other than HTTP/HTTPS and does not reject credentials, query, or fragment components.
- [Verified] Heartbeat recovery has one immediate reconnect attempt and no bounded backoff or explicit terminal state.
- [Verified] Media picker failures are silently skipped; upload “progress” is file count, not transferred bytes; complete file and multipart data are held in memory.
- [Verified] `ItemsViewModel.selectedItem` is written but not consumed, indicating dead state or incomplete navigation intent.
- [Verified] The Keychain account is fixed rather than namespaced to a server identity, making multiple server profiles unsafe.
- [Verified] The client stores CA/device private material but does not use it to authenticate normal API requests.

### Apple release readiness

- [Verified] Deployment targets are hardcoded to 26.5 without a documented support policy.
- [Verified] The project contains a personal development-team identifier and iOS-specific bundle/product naming. Signing must be externalized without requesting credentials during development.
- [Reproduced artifact mismatch] Project settings claim `NSAllowsLocalNetworking`, but the audited built Info.plist did not contain `NSAppTransportSecurity`; the generated artifact, not the project UI, must be the acceptance source.
- [Reproduced artifact gap] The AppIcon catalog has unfilled slots/no source images; the built device artifact had no compiled asset catalog.
- [Verified] Native macOS has no platform documentation, entitlements policy, test target, release/archive command, or packaging definition.
- [Verified; environmentally blocked runtime] The target also advertises `xros`/`xrsimulator` and device family 7 despite no visionOS product requirement; no visionOS runtime is installed. PLAT-001 must remove/defer that accidental claim or explicitly accept and test it.
- [Verified] No privacy-manifest/app-store metadata review exists. Distribution itself is outside this audit and must remain non-deploying.

## Test and tooling deficiencies

- [Verified] No CI workflows or other hosted/local continuous gate configuration.
- [Verified] No Makefile, Docker build, Swift package, SwiftLint/SwiftFormat configuration, or alternate task runner exists; Cargo and the discovered Xcode project/workspace are the authoritative build surfaces.
- [Verified] No Rust toolchain pin, `rust-version`, or documented minimum supported Rust version. The crate uses edition 2024.
- [Verified] No dependency-update automation, vulnerability policy, license policy, or coverage threshold.
- [Verified] No API contract snapshot/parity tests and no negative authorization/CSRF suite.
- [Verified] No media-limit, large-stream, interrupted-upload, compensation, concurrent-backup, or migration-upgrade fixture suite.
- [Verified] No Apple test bundle, shared test scheme, mocked-transport fixture suite, UI tests, accessibility tests, or Mac smoke tests.
- [Reproduced warning] Xcode discovery emits `IDERunDestination: Supported platforms for the buildables in the current scheme is empty`; target/platform settings need normalization.
- [Verified] Documentation fallback commands contain placeholders such as `ios/...` and `<device-id>`, contrary to reproducibility requirements.
- [Verified] Documentation has absolute local filesystem links and stale statements after later SEC work.
- [Verified] `TODO.md` is empty even though history and documentation still describe unfinished work. Completion tracking relied on prose and `IMPLEMENTED.md`; `TASKS.md` now becomes the evidence ledger.
- [Environmentally blocked] No history-aware secret scanner was available, so secret-history cleanliness remains unverified.

## Optional improvements and technical debt

These are not completion blockers unless a product decision promotes them:

Classification: Assumed/deferred from current documentation and product boundaries; none is claimed as missing required behavior.

- Bonjour discovery instead of manual URLs.
- Live NFC/QR scanning; the current scanner boundary honestly reports it is unsupported.
- Full iOS/macOS parity with every web feature, including locations and trips. Existing documentation promises a narrower companion-client feature set.
- Offline wardrobe persistence in Apple clients. The backend remains canonical; any cache needs an explicit consistency design.
- Media thumbnails/previews and richer browsing UX.
- Full mutual TLS, on-device private-key generation, or a dedicated session transport. These are stronger alternatives, not assumed requirements.
- A media-inclusive one-command backup/restore product. Current documentation deliberately defines SQLite backup plus separate media copying.
- Major direct-dependency upgrades. Compatible lock updates and newer majors exist, but upgrades follow green gates and focused compatibility work.
- Broader accessibility and localization work beyond minimum release validation.
- Offline-safe LAN address discovery instead of the hardcoded `8.8.8.8:80` route probe.
- Removal or justification of unused public library surfaces.

## Dependency and dead-code review

[Verified] `cargo update --dry-run` would change 39 compatible packages; no lockfile was changed. [Inferred maintenance opportunity] Several direct dependencies have newer major/minor lines, including Askama, Rand, Rcgen, SHA-2, SQLx, and Tokio. There is no evidence that an upgrade is required to fix a present P0, so upgrades are sequenced after behavior and test gates.

[Verified] No ignored Rust tests or intentionally disabled Rust test modules were found. There are zero doc tests, and the Apple side has no tests to disable. Placeholder behavior does exist in production UI only where it is explicitly labeled future functionality (the scanner boundary); it is not counted as a hidden implementation.

[Verified] The Swift target contains dead/incomplete state (`selectedItem`) and platform-assumption code that is reachable on iOS but invalid on macOS. [Verified call-site absence; intent inferred] Rust public library symbols with no repository call sites include `ServePlan`/`plan_serve`, `MediaStorage::absolute_path`, and `get_trusted_device_by_fingerprint`; public visibility prevents ordinary dead-code warnings, so intent must be verified before removal. [Verified] The most serious production “mock” behavior is not a mock server: it is the trusted-session UX implying authorization while ordinary requests remain anonymous.

## Conservative scope decisions

| ID | Type | Chosen interpretation | Evidence and consequence |
|---|---|---|---|
| AUD-D01 | Assumption | Treat the existing shared SwiftUI target as the intended native macOS client. | The user explicitly includes macOS and the target advertises `macosx`; there is no separate Mac implementation. Repair this target before considering a second target. |
| AUD-D02 | Assumption | Give macOS the same documented companion-client capability subset as iOS, not automatic full web parity. | Repository docs promise selected iOS flows and do not define a Mac product. Any broader matrix needs a product decision. |
| AUD-D03 | Decision | Preserve the backend as the only wardrobe source of truth. | `AGENTS.md` and architecture consistently require this; Apple caches may improve UX but cannot become authoritative. |
| AUD-D04 | Decision | Keep both photo-suggestion paths. | Current code/docs intentionally support backend Codex analysis and manual bootstrap-and-paste use. |
| AUD-D05 | Decision | Do not silently require mTLS or on-device key generation. | `docs/CONNECTIONS.md` identifies them as later refinements. The immediate P0 decision must still cover proof, authorization, server authenticity, confidentiality, replay, and a conservative loopback fallback. |
| AUD-D06 | Decision | Keep media-excluding backup semantics unless separately expanded. | README/CLI explicitly tell operators to copy the media tree separately. Snapshot correctness is required; a new restore product is optional. |
| AUD-D07 | Decision | Treat live scanner support, Bonjour, full client parity, and major dependency upgrades as P2 decisions. | Existing docs label them absent/future; promoting them would invent scope. |
| AUD-D08 | Decision | Make `TASKS.md` authoritative and use `SEC-045` for shared-contract stabilization. | `IMPLEMENTED.md` ends at exactly one top-level `SEC-044`; Prompt 2 requires contracts to be the first implementation milestone. |
| AUD-A09 | Conservative assumption pending M1 | Until the LAN threat model is decided and enforced, validation servers bind to loopback and plaintext LAN operation is not called secure. | Documentation establishes LAN intent but not whether passive/active peers are trusted; choosing otherwise would overstate current protection. |

## Evidence locations

- Server/API routes and error mapping: `src/api/mod.rs`
- Web routing/mutations: `src/web/mod.rs`
- Business rules, PATCH merging, dates, sessions: `src/services/mod.rs`
- SQLite row-count/transaction behavior: `src/repositories/sqlite.rs`
- Backup/export/init/doctor: `src/app/mod.rs`
- Filesystem media boundary: `src/infra/media_storage.rs`
- Certificate generation/storage: `src/infra/trusted_device_authority.rs`
- Schema: `migrations/0001_initial_schema.sql`, `migrations/0002_item_lifecycle_metadata.sql`, `migrations/0003_trusted_device_pairing.sql`
- Contract: `openapi/openapi.json`, `docs/API.md`, `docs/MCP.md`
- Apple entry/navigation: `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOSApp.swift`, `ContentView.swift`
- Apple connection/auth state: `Features/Connection/ConnectionViewModel.swift`, `Networking/APIClient.swift`, `Models/APIModels.swift`
- Apple item/media flows: `Features/Items/`
- Apple tag/scanner flows: `Features/Tags/`, `Services/TagScannerService.swift`
- Target/build settings: `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj`
- Intended status/history: `README.md`, `docs/`, `IMPLEMENTED.md`, and Git history through SEC-044

## Completion condition for this audit phase

This audit phase is complete when the files named below agree, their Markdown is clean, and no production source changed:

- `PROJECT_AUDIT.md`: verified baseline and classified gaps;
- `AGENTS.md`, `src/AGENTS.md`, `ios/AGENTS.md`: exact operating rules;
- `PLANS.md`: living-plan contract;
- `EXECUTION_PLAN.md`: dependency-ordered milestones and worktree ownership;
- `TASKS.md`: granular priorities, dependencies, acceptance, and evidence slots.

Passing the audit phase does not mean the product is complete. Implementation begins only with the exact `SEC-045` milestone defined in `EXECUTION_PLAN.md`.
