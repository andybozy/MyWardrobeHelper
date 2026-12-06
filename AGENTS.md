# MyWardrobeHelper repository instructions

## Product and architecture

- The Rust backend is the canonical source of truth for the server-rendered web UI, `/api/v1`, MCP, and Apple clients.
- Keep one stable-Rust backend binary, SQLite structured storage, and filesystem media under the configured data directory.
- Keep the browser UI server-rendered. Do not add a Node frontend, React, Tailwind, HTMX, Electron, or a second business-rule implementation.
- Apple apps are clients only. Do not add a client-side authoritative wardrobe database.
- iOS/iPadOS and native macOS share one SwiftUI app target. Support is limited to the workflows and OS versions documented in `docs/IOS.md` and `docs/MACOS.md`; do not infer full feature parity or split targets without an approved task.
- Preserve both documented item-suggestion paths: backend-side Codex analysis and manual personal-ChatGPT paste/import. Both must pass through backend validation.

Read `PROJECT_AUDIT.md`, `EXECUTION_PLAN.md`, and `TASKS.md` before implementation work. `TASKS.md` is the granular backlog; `EXECUTION_PLAN.md` owns ordering and path ownership; `PLANS.md` defines the required living-plan format.

## Scope and safety

- Make the smallest change that satisfies one ready task and its acceptance criteria.
- Do not expand Apple feature parity, add live NFC/QR behavior, redefine backup/export as full restore, or choose mutual TLS/on-device key generation without the decision required by `TASKS.md`.
- Never use or print production credentials, signing identities, Keychain contents, private keys, pairing codes, session tokens, or real wardrobe data.
- Do not run destructive migrations, delete `.data`, or use the repository's real data directory for tests. Create a temporary data directory.
- Bind audit/smoke servers explicitly to `127.0.0.1`. `run` defaults to loopback; `--lan` enables the companion HTTPS listener on base port + 2 while operator HTTP and MCP stay on loopback.
- Do not deploy, notarize, archive for distribution, contact production services, or make unrelated dependency upgrades.
- Adding dependencies, changing public wire contracts, editing migrations already shipped, or touching many files requires an explicit task and a rollback note.

## Required baseline commands

Run from the repository root.

Rust formatting, lint, build, and tests:

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo build --locked --release --all-features
cargo run --locked -- help
```

Safe CLI/migration smoke against throwaway data:

```bash
(
  set -euo pipefail
  audit_root="$(mktemp -d /tmp/mywardrobehelper-audit.XXXXXX)"
  trap 'rm -rf "$audit_root"' EXIT
  cargo run --locked -- --data-dir "$audit_root/data" init
  cargo run --locked -- --data-dir "$audit_root/data" doctor
  cargo run --locked -- --data-dir "$audit_root/data" backup
  cargo run --locked -- --data-dir "$audit_root/data" export
)
```

For a local HTTP smoke, use loopback and throwaway data. This exact baseline uses port 18787; if discovery shows it is occupied, record another explicit port in the active plan before running.

```bash
(
  set -euo pipefail
  smoke_root="$(mktemp -d /tmp/mywardrobehelper-http.XXXXXX)"
  smoke_pid=''
  cleanup_smoke() {
    if [ -n "$smoke_pid" ]; then
      kill "$smoke_pid" 2>/dev/null || true
      wait "$smoke_pid" 2>/dev/null || true
    fi
    rm -rf "$smoke_root"
  }
  trap cleanup_smoke EXIT INT TERM
  ./target/release/mywardrobehelper --data-dir "$smoke_root/data" init >/dev/null 2>&1
  ./target/release/mywardrobehelper --data-dir "$smoke_root/data" --host 127.0.0.1 --port 18787 serve >"$smoke_root/server.log" 2>&1 &
  smoke_pid=$!
  smoke_ready=1
  for attempt in 1 2 3 4 5 6 7 8 9 10; do
    if curl --fail --silent http://127.0.0.1:18787/api/v1/health >/dev/null; then
      smoke_ready=0
      break
    fi
    sleep 1
  done
  test "$smoke_ready" -eq 0
  curl --fail --silent --location http://127.0.0.1:18787/ >/dev/null
  test "$(curl --silent --show-error --output "$smoke_root/anonymous-info.json" --write-out '%{http_code}' http://127.0.0.1:18787/api/v1/server-info)" = 401
  jq -e '.error.code == "SESSION_REQUIRED"' "$smoke_root/anonymous-info.json" >/dev/null
)
```

Discover Apple targets and destinations before building:

```bash
find . \( -name '*.xcworkspace' -o -name '*.xcodeproj' \) -print
xcodebuild -list -json \
  -workspace ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace
xcodebuild -list -json \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
xcrun simctl list devices available
xcodebuild -showdestinations \
  -workspace ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace \
  -scheme MyWardrobeHelperiOS
xcodebuild -showdestinations \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS
plutil -lint \
  ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj
xmllint --noout \
  ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace/contents.xcworkspacedata
```

Unsigned iOS build:

```bash
(
  set -euo pipefail
  derived_data="$(mktemp -d /tmp/mywardrobehelper-ios-derived.XXXXXX)"
  trap 'rm -rf "$derived_data"' EXIT
  xcodebuild \
    -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
    -scheme MyWardrobeHelperiOS \
    -configuration Debug \
    -destination 'generic/platform=iOS Simulator' \
    -derivedDataPath "$derived_data" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
    build
)
```

If a compile-only Swift check is needed and an iOS Simulator SDK is installed:

```bash
sdk_path="$(xcrun --sdk iphonesimulator --show-sdk-path)"
sdk_version="$(xcrun --sdk iphonesimulator --show-sdk-version)"
find ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS \
  -name '*.swift' -print0 | \
  xargs -0 xcrun swiftc -typecheck \
    -sdk "$sdk_path" -target "arm64-apple-ios${sdk_version}-simulator"
```

Do not use placeholder paths such as `ios/...` or an undiscovered `<device-id>` in verification evidence. The app and UI-test schemes are `MyWardrobeHelperiOS` and `MyWardrobeHelperUITests`; `scripts/verify_local.sh` runs the configured non-deploying local gates. See `docs/VERIFY_LOCAL.md`, `docs/MACOS.md`, and `docs/APPLE_RELEASE.md` for the current test, platform, and release-artifact boundaries.

## Coding conventions

- Put validation, normalization, authorization decisions, and multi-entity business rules in `src/services/`.
- Web, API, and MCP handlers call the service layer; they must not reproduce domain rules.
- Repository mutators must report whether a row changed. Composite database/filesystem work needs an explicit consistency strategy and failure tests.
- Treat OpenAPI, Rust wire DTOs, MCP schemas, and Swift request/response models as one contract change with one owner.
- PATCH DTOs must preserve missing versus explicit `null` when fields are clearable.
- Return stable machine-readable error codes; clients must not branch on English substrings.
- Keep mutable data outside the binary and repository.
- Preserve nearby Rust and Swift style. Avoid new abstractions unless the task requires one.

## Tracking and Git rules

- Use `completion/integration` as the integration branch for completion work. Component branches/worktrees may be created only from its documented milestone commit and must integrate back through it; do not implement completion tasks directly on `main`.
- Before work: run `git status --short --branch` and read the active task, its dependencies, and its path owner.
- Do not edit a path assigned to another concurrent worktree. Contract files and `project.pbxproj` always have one owner.
- Keep unrelated dirty files untouched. Stage only explicit paths with `git add -- <paths>` and verify with `git diff --cached --name-only`.
- Do not force-push, rewrite shared history, reset hard, delete user branches, or push unless explicitly requested.
- An implementation completion commit contains exactly one top-level `SEC-XXX` section. Before implementation, add the selected execution unit to `TODO.md`; on full completion, move that exact section to `IMPLEMENTED.md` and use a matching commit subject. The user-required Prompt 1 documentation checkpoint (`AUD-001`) is the sole governance exception and contains no production SEC.
- Do not mark a task or SEC section done while any acceptance criterion, documentation update, or required command is failing.

## Documentation ownership

- Update `README.md` for product scope, commands, or status changes.
- Update `docs/API.md` and `openapi/openapi.json` together for API changes.
- Update `docs/MCP.md` and `docs/CODEX_SETUP.md` for MCP/Codex changes.
- Update `docs/IOS.md` for iOS-visible behavior. Add and maintain macOS documentation once the macOS scope task is accepted.
- Update `docs/TAGS.md` for tag behavior and `docs/CONNECTIONS.md` for trust/session behavior.
- Record discoveries, decisions, progress, and verification evidence in the active execution plan while working.

## Definition of done

A task is done only when:

- its dependencies are complete and its acceptance criteria are demonstrably met;
- business rules exist once in the backend service layer;
- affected wire contracts, clients, OpenAPI, and docs agree;
- focused regression tests cover success and failure paths;
- all required Rust gates pass;
- affected Apple Debug/Release builds and configured tests pass for every claimed platform;
- no real data, credentials, generated build output, or unrelated changes are included;
- `git diff --check` passes and verification commands with exit status are recorded;
- rollback/recovery instructions remain valid.
