# Completion task ledger

- Created: 2026-07-15
- Last updated: 2026-12-06
- Source of truth for gap status: this file
- Execution order and ownership: `EXECUTION_PLAN.md`
- Finding evidence: `PROJECT_AUDIT.md`

## Status and evidence rules

Statuses are `IN PROGRESS`, `READY`, `BLOCKED`, `PENDING`, `DEFERRED`, and `DONE`.

- `READY`: dependencies are done or the task has none; an owner may start after claiming its paths.
- `BLOCKED`: a named task or decision prevents safe implementation.
- `PENDING`: sequenced later, with no immediate external decision required.
- `DEFERRED`: optional scope that must not enter the critical path without an explicit product decision.
- `DONE`: every acceptance criterion, documentation update, and verification command passes on the completion revision and the matching SEC unit is recorded.

Evidence must include date, exact command/probe, exit status, and result. A baseline failure is evidence that a task exists, not evidence of completion. Owners update both the index and detailed task entry; they do not erase earlier failures.

`AUD-001` is the one governance-only exception to SEC commit tracking: it records this user-requested read-only audit/planning phase and may become `DONE` after its documentation checks without a production SEC. Every implementation task must map to exactly one SEC completion unit before `DONE`; one SEC may group tightly coupled ordered tasks only when `EXECUTION_PLAN.md` lists that mapping explicitly. SEC-045 groups BASE-001, BASE-002, PLAT-001, CON-001, TEST-APPLE-001, and CON-002 as the shared-contract milestone.

## Index

| ID | Priority | Class | Status | Component | Depends on | Short outcome |
|---|---|---|---|---|---|---|
| AUD-001 | P0 | Tooling/audit | DONE | Repository | — | Evidence-based baseline and executable plans |
| BASE-001 | P0 | Reproduced defect | DONE | Server | AUD-001 | Required Clippy gate is green |
| BASE-002 | P0 | Tooling deficiency | DONE | Repository | BASE-001 | Pinned Rust baseline and exact local gate policy |
| PLAT-001 | P0 | Required behavior | DONE | Apple/shared | BASE-002 | Approved iOS/macOS feature and platform matrix |
| CON-001 | P0 | Architecture blocker | DONE | Shared contract | PLAT-001 | Frozen v1 auth, PATCH, media, error, and compatibility semantics |
| TEST-APPLE-001 | P0 | Tooling deficiency | DONE | Apple/shared | CON-001 | Cross-platform contract/model test harness |
| CON-002 | P0 | Contract deficiency | DONE | Shared contract | CON-001, TEST-APPLE-001 | Canonical cross-transport contract and fixtures |
| AUTH-001 | P0 | Security blocker | DONE | Server/API | CON-002 | Local-operator pairing and protected-route matrix |
| AUTH-002 | P0 | Security blocker | DONE | Server/API | AUTH-001, CON-002 | Proof of credential possession and enforced sessions |
| AUTH-003 | P0 | Security blocker | DONE | Server/web | AUTH-002 | CSRF-safe authenticated web mutations |
| SAFE-001 | P0 | Security blocker | DONE | Server/infra | AUTH-002 | Private file modes, redacted info, safe audit logging |
| PATCH-001 | P0 | Reproduced defect | DONE | Shared contract | AUTH-003, SAFE-001 | Explicit null clears optional values across transports |
| MEDIA-001 | P0 | Reproduced defect | DONE | Server + Apple | PATCH-001 | Explicit media policy, bounded transfer, stable errors |
| MAC-001 | P0 | Reproduced defect | DONE | macOS/shared Apple | CON-002 | Native Mac build and platform-adapter baseline |
| DATA-001 | P1 | Correctness defect | DONE | Server | MEDIA-001 | Stable FK/not-found validation semantics |
| DATA-002 | P1 | Correctness defect | DONE | Server | DATA-001 | Nested mutations verify ownership and affected rows |
| DATA-003 | P1 | Correctness defect | DONE | Server/media | DATA-002 | Media metadata/files remain consistent on failure |
| DATA-004 | P1 | Correctness defect | DONE | Server | DATA-003 | Real calendar-date validation |
| WEB-001 | P1 | Correctness defect | DONE | Server/web | DATA-004 | Expected web failures stay actionable and private |
| ANALYZE-001 | P1 | Operability/security | DONE | Server/Codex | WEB-001 | Bounded analysis work and scratch cleanup |
| BACKUP-001 | P1 | Integrity risk | DONE | Server/persistence | BASE-002, MEDIA-001 | Snapshot-consistent SQLite backup/export evidence |
| IOS-002 | P1 | Required behavior | DONE | iOS/shared Apple | CON-002 | Safe URL/profile/session/retry behavior |
| IOS-001 | P1 | Required behavior | DONE | iOS | IOS-002, MEDIA-001 | Correct item/detail/navigation refresh behavior |
| IOS-003 | P1 | Required behavior | DONE | iOS | IOS-002, MEDIA-001 | Honest media errors and bounded upload UX |
| MAC-002 | P1 | Required behavior | DONE | macOS | MAC-001, IOS-002, MEDIA-001 | Documented Mac companion behavior and tests |
| QA-001 | P1 | Tooling deficiency | DONE | Quality/infrastructure | CON-002 | Fail-fast local verification harness for frozen gates |
| REL-001 | P1 | Release deficiency | DONE | Apple/release | MAC-002, IOS-001, IOS-002, IOS-003 | ATS, icons, support policy, signing, privacy validation |
| CI-001 | P1 | Tooling deficiency | DONE | Repository | QA-001, REL-001, ANALYZE-001, BACKUP-001 | Security, dependency, coverage, and contract automation |
| DOC-001 | P1 | Documentation defect | DONE | Documentation | CI-001 | Accurate commands/contracts/status without local links |
| DEP-001 | P2 | Technical debt | DEFERRED | Server/dependencies | CI-001 | Deliberate dependency and package-metadata maintenance |
| DISC-001 | P2 | Optional improvement | DEFERRED | Apple/networking | REL-001 | Bonjour discovery |
| SCAN-001 | P2 | Optional improvement | DEFERRED | Apple/tags | REL-001 | Live NFC/QR scanner implementation |
| PARITY-001 | P2 | Optional improvement | DEFERRED | Apple/product | MAC-002 | Product-approved locations/trips/full client parity |
| CACHE-001 | P2 | Optional improvement | DEFERRED | Apple/persistence | MAC-002 | Non-authoritative offline cache |
| MEDIAUX-001 | P2 | Optional improvement | DEFERRED | Apple/media | IOS-003, MAC-002 | Media previews/thumbnails |
| BACKUP-002 | P2 | Optional improvement | DEFERRED | Server/operator | BACKUP-001 | Media-inclusive backup/restore product |
| HARDEN-001 | P2 | Optional security | DEFERRED | Shared security | AUTH-002 | mTLS or on-device key generation |
| A11Y-001 | P2 | Optional improvement | DEFERRED | Apple/UI | REL-001 | Expanded accessibility/localization coverage |
| CONF-001 | P2 | Technical debt | DEFERRED | Server/config | DOC-001 | Offline-safe LAN address discovery |
| CLEAN-001 | P2 | Technical debt | DEFERRED | Server/maintenance | DOC-001 | Verify or remove unused public library surfaces |

## Classification views

- Incomplete required behavior: PLAT-001, MAC-001, IOS-001, IOS-002, IOS-003, MAC-002, REL-001.
- Reproducible defects: BASE-001, AUTH-001 (pairing race), PATCH-001, MEDIA-001, TEST-APPLE-001, MAC-001.
- Architectural/security blockers: CON-001, CON-002, AUTH-001, AUTH-002, AUTH-003, SAFE-001.
- Test/tooling/documentation deficiencies: AUD-001, BASE-002, TEST-APPLE-001, QA-001, CI-001, DOC-001.
- Required correctness/operability: DATA-001, DATA-002, DATA-003, DATA-004, WEB-001, ANALYZE-001, BACKUP-001.
- Optional improvements/technical debt: every P2 task.

Tasks may appear in more than one view; the index `Class` column records the primary classification.

## Audit finding map

| Audit finding | Owning task IDs |
|---|---|
| Audit validation and planning governance | AUD-001 |
| SEC-B01 anonymous data/mutations | AUTH-001, AUTH-002 |
| SEC-B02 replayable/plaintext pairing and LAN threat | CON-001, AUTH-001, AUTH-002 |
| SEC-B03 CSRF | AUTH-003 |
| SEC-B04 permissive sensitive file modes | SAFE-001 |
| SEC-B05 path/operational disclosure | SAFE-001, WEB-001 |
| SEC-B06 same-origin active media | MEDIA-001, AUTH-003 |
| DEF-001 explicit-null no-op | PATCH-001 |
| DEF-002 implicit multipart limit | MEDIA-001 |
| DEF-003 native macOS compile/network baseline | PLAT-001, MAC-001 |
| DEF-004 Clippy failure | BASE-001 |
| DEF-005 absent Apple tests | TEST-APPLE-001 |
| DEF-006 concurrent approval reuse | AUTH-001 |
| Contract/schema/error drift | CON-001, CON-002 |
| FK, row-count, date, and composite-media correctness | DATA-001, DATA-002, DATA-003, DATA-004 |
| Web errors/diagnostics/disclosure | WEB-001 |
| Unbounded Codex subprocess/scratch work | ANALYZE-001 |
| Backup/export snapshot risk | BACKUP-001 |
| iOS state/connection/media gaps | IOS-001, IOS-002, IOS-003 |
| Apple platform/release gaps | PLAT-001, MAC-001, MAC-002, REL-001 |
| CI/toolchain/security/coverage/doc gaps | BASE-002, QA-001, CI-001, DOC-001 |
| Optional/dead/config findings | DEP-001, DISC-001, SCAN-001, PARITY-001, CACHE-001, MEDIAUX-001, BACKUP-002, HARDEN-001, A11Y-001, CONF-001, CLEAN-001 |

## Exact verification command profiles

All commands run from the repository root. In each task card, the title plus `Baseline evidence` is the problem statement, and that same line is the initial verification-evidence field. The owner appends dated exit status, commit, and completion evidence rather than replacing it. The detailed `Verification` line defines behavioral assertions; this table supplies its exact command set. The audit-finding and parallelization tables are part of every referenced task record.

### V-RUST

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo build --locked --release --all-features
```

### V-CLI

```bash
(
  set -euo pipefail
  task_root="$(mktemp -d /tmp/mywardrobehelper-task.XXXXXX)"
  trap 'rm -rf "$task_root"' EXIT
  cargo run --locked -- --data-dir "$task_root/data" init
  cargo run --locked -- --data-dir "$task_root/data" doctor
  cargo run --locked -- --data-dir "$task_root/data" backup
  cargo run --locked -- --data-dir "$task_root/data" export
  cargo run --locked -- --data-dir "$task_root/data" logs recent
)
```

### V-CONTRACT

```bash
jq empty openapi/openapi.json
cargo test --locked --all-features
(
  set -euo pipefail
  ios_derived="$(mktemp -d /tmp/mywardrobehelper-contract-ios.XXXXXX)"
  mac_derived="$(mktemp -d /tmp/mywardrobehelper-contract-macos.XXXXXX)"
  trap 'rm -rf "$ios_derived" "$mac_derived"' EXIT
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0' -derivedDataPath "$ios_derived" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO -parallel-testing-enabled NO test
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=macOS,arch=arm64' -derivedDataPath "$mac_derived" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO -parallel-testing-enabled NO test
)
```

The shared scheme runs the contract bundle without compiling the app UI. Both test actions first passed in TEST-APPLE-001. Rediscover the simulator destination if the runtime changes.

### V-APPLE-BUILD

```bash
(
  set -euo pipefail
  ios_debug="$(mktemp -d /tmp/mywardrobehelper-ios-debug.XXXXXX)"
  ios_release="$(mktemp -d /tmp/mywardrobehelper-ios-release.XXXXXX)"
  mac_debug="$(mktemp -d /tmp/mywardrobehelper-macos-debug.XXXXXX)"
  mac_release="$(mktemp -d /tmp/mywardrobehelper-macos-release.XXXXXX)"
  trap 'rm -rf "$ios_debug" "$ios_release" "$mac_debug" "$mac_release"' EXIT
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=iOS Simulator' -derivedDataPath "$ios_debug" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Release -destination 'generic/platform=iOS' -derivedDataPath "$ios_release" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath "$mac_debug" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Release -destination 'generic/platform=macOS' -derivedDataPath "$mac_release" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
)
```

For `V-APPLE-IOS`, run discovery and the two iOS commands from this profile. Native app builds additionally become mandatory at MAC-001. The native M1 test action builds the model and transport sources independently of the app.

### V-AUDIT-DOC

```bash
if rg -n '\[[^]]+\]\((file://)?/Users/[^)]*\)' AGENTS.md src/AGENTS.md ios/AGENTS.md PROJECT_AUDIT.md PLANS.md EXECUTION_PLAN.md TASKS.md; then
  echo 'machine-local Markdown link found' >&2
  exit 1
fi
git diff --check
git diff --cached --check
git status --short
git diff --stat
git diff --cached --stat
```

Absolute paths recorded as command working-directory evidence in `PROJECT_AUDIT.md` are permitted; machine-local Markdown links are not.

### V-DOC-DIFF

This gate rejects machine-local Markdown links and placeholder device paths in the published guides. AUD-001 records the original documentation baseline.

```bash
if rg -n '\]\((file://)?/Users/[^)]*\)' README.md docs; then
  echo 'machine-local Markdown link found' >&2
  exit 1
fi
if rg -n 'ios/[.][.][.]|<device[-]id>' README.md docs; then
  echo 'placeholder path found' >&2
  exit 1
fi
git diff --check
git diff --cached --check
git status --short
git diff --stat
git diff --cached --stat
```

### V-SECURITY-REPRO

The historical probes in `PROJECT_AUDIT.md` exercised anonymous baseline routes. On the authenticated backend, run the focused integration regressions through the production router with disposable identities and storage, then V-RUST and V-CONTRACT. For AUTH-001 use `cargo test --locked --all-features pairing`, `cargo test --locked --all-features operator_`, `cargo test --locked --all-features authority_anchor` and `cargo test --locked --all-features bridge_`. These verify named status codes, the concurrent single-consumption outcome, file modes, and rollbacks. Each following task records its equivalent focused command and keeps the original security assertion.

### V-CI

Run the verification phases from a complete checkout. The Rust phase needs the pinned Rust toolchain, its LLVM tools and network access to the public tool releases and advisory database. The Apple phase runs on an Apple silicon Mac with Xcode 27.2. The additional Windows process-tree command and tool versions are in [the CI guide](docs/CI.md).

```bash
scripts/verify_ci.sh lint
scripts/verify_ci.sh rust
scripts/verify_ci.sh apple
```

The hosted workflow uses the same commands and has read-only repository access. Publishing a revision or triggering a hosted run requires explicit operator authorization.

### V-QUALITY

```bash
bash -n scripts/verify_local.sh
scripts/verify_local.sh
```

QA-001 added the local verification command and its failure-propagation and cleanup self-test. Both operate on disposable state.

## Verification profile and parallelization matrix

| Task IDs | Required profiles | Parallelization constraint |
|---|---|---|
| AUD-001 | All baseline commands in `PROJECT_AUDIT.md`, V-AUDIT-DOC | Single integration worktree; documentation only |
| BASE-001, BASE-002 | V-RUST, V-DOC-DIFF | Sequential inside SEC-045 |
| PLAT-001 | V-APPLE-IOS, project lint, V-DOC-DIFF | SEC-045 Apple architecture owner; project settings single-owner |
| CON-001 | Contract decision review, V-RUST, V-DOC-DIFF | One SEC-045 contract owner |
| TEST-APPLE-001, CON-002 | V-RUST, V-CONTRACT, V-APPLE-IOS, V-DOC-DIFF | One SEC-045 contract owner; includes iOS and native macOS model/transport tests |
| AUTH-001, AUTH-002 | V-RUST, V-CONTRACT, V-SECURITY-REPRO | Sequential API/security owner |
| AUTH-003, SAFE-001 | V-RUST, V-SECURITY-REPRO | Parallel only after AUTH-002 and only on the disjoint paths in `EXECUTION_PLAN.md` |
| PATCH-001, MEDIA-001 | V-RUST, V-CONTRACT, V-SECURITY-REPRO | Sequential; frozen contract changes require reopening SEC-045 |
| MAC-001 | V-CONTRACT, V-APPLE-BUILD | Prompt-3 macOS worktree owns only the named view/platform-adapter paths; project metadata remains central |
| DATA-001, DATA-002, DATA-003, DATA-004, WEB-001, ANALYZE-001 | V-RUST, V-CLI, V-DOC-DIFF | Sequential server chain due service/repository/API overlap |
| BACKUP-001 | V-RUST, V-CLI, V-DOC-DIFF | Parallel only if confined to `src/app/` and a disjoint new helper |
| IOS-002 | V-CONTRACT, V-APPLE-BUILD | Prompt-3 iOS worktree exclusively owns APIClient/profile/session paths; no MAC-001 view or project edits |
| QA-001 | V-QUALITY, V-RUST, V-CONTRACT | Prompt-3 quality worktree; new local tooling only, no central/production paths |
| IOS-001, IOS-003, MAC-002 | V-CONTRACT, V-APPLE-BUILD | May split only after their listed auth/media/platform dependencies; no shared project/model edits |
| REL-001 | V-CONTRACT, V-APPLE-BUILD, V-DOC-DIFF | Apple project/release settings single-owner |
| CI-001 | V-CI plus every upstream profile | Runs only after all required branches integrate |
| DOC-001 | V-DOC-DIFF plus command smoke | Runs last on integration branch |
| DEP-001 | V-RUST, V-CONTRACT, V-CI | Deferred; dependency groups and any additional compatibility command require an accepted living plan |
| DISC-001 | V-CONTRACT, V-APPLE-BUILD | Deferred; live-LAN discovery smoke is unavailable until scope and service identity are approved |
| SCAN-001 | V-CONTRACT, V-APPLE-BUILD | Deferred; hardware command/destination is unavailable until supported tag technology is approved |
| PARITY-001 | V-CONTRACT, V-APPLE-BUILD, V-DOC-DIFF | Deferred; approved-capability UI commands are unavailable until the product matrix exists |
| CACHE-001 | V-CONTRACT, V-APPLE-BUILD | Deferred; cache migration/reconnect command is unavailable until storage design is accepted |
| MEDIAUX-001 | V-CONTRACT, V-APPLE-BUILD | Deferred; media-fixture/UI command is unavailable until preview and cache policy is accepted |
| BACKUP-002 | V-RUST, V-CLI | Deferred; no restore command exists at baseline and archive design requires approval |
| HARDEN-001 | V-RUST, V-CONTRACT, V-SECURITY-REPRO | Deferred; protocol-specific command is unavailable until the threat-model decision is accepted |
| A11Y-001 | V-APPLE-BUILD | Deferred; hardware accessibility audit command/destinations require an approved test matrix |
| CONF-001 | V-RUST, V-CLI | Deferred; focused offline-network command must be added with the accepted implementation |
| CLEAN-001 | V-RUST, V-DOC-DIFF | Deferred; exact public-API compatibility command depends on the retain/remove decision |

## P0 tasks

### AUD-001 — Establish the independently verifiable baseline

- Status: `DONE`
- Owner: completion coordinator
- Affected paths: `PROJECT_AUDIT.md`, `AGENTS.md`, `src/AGENTS.md`, `ios/AGENTS.md`, `PLANS.md`, `EXECUTION_PLAN.md`, `TASKS.md`
- Dependencies: none
- Acceptance criteria:
  - Server, iOS, macOS, contracts, build/release, history, documentation, and test infrastructure are covered.
  - Reproduced defects are separated from inspected risks and optional work.
  - Exact safe commands, ownership, dependencies, rollback, and stopping rules are recorded.
  - No production code, dependency, generated artifact, credential, or user data is changed.
- Verification: run the complete `PROJECT_AUDIT.md` baseline matrix, V-AUDIT-DOC, task/DAG structure checks, and a staged path review on `completion/integration`.
- Baseline evidence: all commands and outcomes in `PROJECT_AUDIT.md`; final evidence is `git diff --check`, Markdown structure checks, and a path-scoped diff review.
- Completion evidence: 2026-07-15 baseline matrix rerun recorded in `PROJECT_AUDIT.md`; task/index dependency checks passed; `git diff --check` passed on the documentation-only checkpoint branch before commit.

### BASE-001 — Restore the mandatory Rust lint gate

- Status: `DONE` in SEC-045
- Owner: server baseline owner
- Affected paths: `src/services/mod.rs`, focused tests only if behavior needs protection
- Dependencies: AUD-001
- Acceptance criteria:
  - Fix only the reported redundant closure and chained replacements with no observable behavior change.
  - Formatting, Clippy with warnings denied, all tests, and Release build pass.
- Verification:
  - `cargo fmt --all -- --check`
  - `cargo clippy --locked --all-targets --all-features -- -D warnings`
  - `cargo test --locked --all-features`
  - `cargo build --locked --release --all-features`
- Baseline evidence: 2026-07-15, Clippy exit 101 with three diagnostics in `src/services/mod.rs`; tests exit 0 with 85 passing.
- Completion evidence: 2026-12-06, V-RUST and V-DOC-DIFF exited 0. The four import-focused tests and all 85 Rust tests passed. The Release build requires an unstripped SQLx build-time macro on the current Mac. See the M1 evidence in `EXECUTION_PLAN.md`.

### BASE-002 — Pin and document the baseline toolchains

- Status: `DONE` in SEC-045
- Owner: repository/tooling owner
- Affected paths: `rust-toolchain.toml` or agreed equivalent, `Cargo.toml`, command documentation
- Dependencies: BASE-001
- Acceptance criteria:
  - Pin/document the supported Rust toolchain and `rust-version` consistently.
  - Record the required Xcode/Swift discovery policy without pinning a machine-specific simulator UUID.
  - Keep all local gate commands exact, unsigned for Apple compilation, and isolated from real `.data`.
  - Leave hosted automation, dependency/security tools, and coverage policy to CI-001 after their gates exist.
- Verification: `rustup show active-toolchain`, `cargo metadata --no-deps --format-version 1`, all required Rust gates, and the documented Xcode discovery/build commands.
- Baseline evidence: no CI directory, toolchain pin, or `rust-version`; local Rust 1.95.0 and Xcode 26.6 were used.
- Completion evidence: 2026-12-06, the active override is 1.95.0 with Clippy and rustfmt, Cargo metadata reports Rust 1.95, and V-RUST and V-DOC-DIFF passed. Xcode 27.2 discovery, unsigned iOS Debug and Release builds, and temporary-data CLI/loopback smoke passed.

### PLAT-001 — Freeze the Apple platform and capability matrix

- Status: `DONE` in SEC-045
- Owner: Apple architecture owner
- Affected paths: decision record under `docs/`, `docs/IOS.md`, new macOS documentation, Xcode target strategy section, `TASKS.md`
- Dependencies: BASE-002
- Acceptance criteria:
  - Confirm that the existing SwiftUI target remains shared for iOS and native macOS unless evidence requires a separate target.
  - Define the required common companion feature subset, platform-specific UX, minimum OS policy, supported architectures, and release/non-release destinations.
  - Remove/defer the unclaimed visionOS platforms/device family or explicitly promote them with a runtime and acceptance matrix; do not leave an accidental platform claim.
  - Explicitly keep full web parity, Bonjour, live scanning, and offline authority out of required scope unless separately approved.
  - Define which Swift files become shared, iOS-only, and macOS-only before parallel worktrees edit them.
- Verification: decision log reviewed against README, `docs/IOS.md`, target settings, and user-required macOS scope; `xcodebuild -list -json` and `-showdestinations` attached as evidence.
- Baseline evidence: target advertises iOS/macOS/visionOS, docs discuss only iOS, and macOS build exits 65.
- Completion evidence: 2026-12-06, `docs/MACOS.md` records scope, architecture and platform ownership. Project and workspace discovery, lint and unsigned iOS Debug/Release builds passed after removing visionOS. The full native build still exits 65 on UIKit and remains assigned to MAC-001.

### CON-001 — Freeze v1 shared-interface semantics

- Status: `DONE` in SEC-045
- Owner: single contract owner
- Affected paths: decision records under `docs/`, `docs/CONNECTIONS.md`, `docs/IOS.md`, `TASKS.md`, and `EXECUTION_PLAN.md`; live OpenAPI/DTO behavior remains unchanged until implementation tasks
- Dependencies: PLAT-001
- Acceptance criteria:
  - Define public/protected/operator-only route and MCP-tool matrices.
  - Define pairing initiation, proof of possession, session presentation/expiry/revocation, web authentication, and CSRF behavior without assuming mTLS.
  - Define the LAN threat model: passive/active peer assumptions, server authentication, enrollment-secret exposure, bearer replay, and the conservative loopback-only fallback if safe LAN transport is not yet available.
  - Define absent/value/null PATCH semantics, nested-resource 404/409 rules, stable error code/details/request ID, media size/type/count limits, current unpaginated collection behavior, versioning, and additive/breaking compatibility rules.
  - Define how iOS and macOS identify profiles and present credentials.
  - Include migration and backward-compatibility behavior for existing trusted devices.
- Verification: concrete JSON examples and authorization tables are reviewable; a reviewer can implement each dependent task without making a new public-behavior choice. Executable cross-language fixtures belong to CON-002.
- Baseline evidence: anonymous routes, replayable certificate text, null-clearing reproduction, upload-limit reproduction, and schema drift in `PROJECT_AUDIT.md`.
- Completion evidence: 2026-12-06, reviewed the matrices, examples and migration in `docs/V1_CONTRACT.md`. The user selected TLS in the Rust binary and approved its TLS and cryptography dependencies. V-RUST, OpenAPI syntax and V-DOC-DIFF passed. Runtime enforcement stays with the AUTH, PATCH and MEDIA tasks.

### CON-002 — Enforce Rust/OpenAPI/MCP/Swift contract parity

- Status: `DONE` in SEC-045
- Owner: single contract owner
- Affected paths: `openapi/openapi.json`, `src/api/mod.rs`, MCP schema declarations, domain DTOs, Swift `Models/APIModels.swift`, contract fixtures/tests, `docs/API.md`, `docs/MCP.md`
- Dependencies: CON-001, TEST-APPLE-001
- Acceptance criteria:
  - A reusable committed fixture/parity harness covers canonical success/error/suggestion/session/PATCH/media declarations and backward-compatible examples.
  - Rust serialization, OpenAPI schemas, MCP schemas, and Swift decoding/encoding agree on routes/methods, names, identifiers, required/optional/null states, enums, dates, current unpaginated collection shapes, rich suggestion fields, authentication declarations, status codes, and the stable error envelope.
  - Contract tests validate pure serialization/schema/interface agreement. AUTH-002, PATCH-001, and MEDIA-001 remain open for runtime enforcement and may not change the frozen interface without reopening this task.
  - Apple client preserves server error code, message, details, and request ID without English-substring control flow.
  - A deterministic local parity command fails on schema or fixture drift; CI-001 later invokes that same command.
- Verification: focused Rust contract tests, OpenAPI semantic validation command selected in the plan, and Apple unit tests over the same fixtures.
- Baseline evidence: `jq empty` passes syntax only; suggestion and error models have semantic drift and there is no parity test.
- Completion evidence: 2026-12-06, V-RUST, V-CONTRACT, V-APPLE-IOS and V-DOC-DIFF exited 0. Seven focused Rust checks and seven XCTest cases on each Apple platform cover fixture values, bidirectional PATCH, structured failures, auth declarations, route/tool inventory and credential request shapes. AUTH-002 owns the two declared pending routes.

### AUTH-001 — Restrict pairing and declare protected routes

- Status: `DONE` in SEC-046
- Owner: server security owner
- Affected paths: `src/api/mod.rs`, `src/web/mod.rs`, `src/services/mod.rs`, authentication middleware/extractors, focused API/web tests, docs
- Dependencies: CON-002
- Acceptance criteria:
  - Pairing approvals can be initiated/inspected only through the chosen local-operator boundary.
  - Approval codes are expiring, atomically single-use under concurrency, and protected by bounded failed-attempt/rate-limit behavior.
  - Trusted-device/session inventory is not anonymous.
  - Every route is explicitly public, protected, or operator-only; unclassified routes fail closed.
  - Health remains minimal and deliberately public only if the decision record says so.
- Verification: negative requests without credentials, wrong-scope requests, expired/reused/brute-force attempts, a 16-way single-code completion race, approved bootstrap, and normal protected requests; all return stable documented outcomes and at most one trusted device is created.
- Baseline evidence: `src/api/mod.rs::router` exposes all listed routes with no auth layer.
- Completion evidence: 2026-12-06, V-RUST passed 112 tests. Focused pairing, operator, anchor and MCP bridge tests exercise route scope, one successful enrollment from 16 concurrent consumers, bounded attempts, upgrades, rotation and private storage. A fresh loopback server and MCP bridge passed login, health, protected-item denial and local operator pairing.

### AUTH-002 — Require credential possession and use sessions

- Status: `DONE` in SEC-047
- Owner: server security owner
- Affected paths: trusted-device authority/service/repository and migrations if required, API middleware/routes, server contract docs/tests; no Apple source
- Dependencies: AUTH-001, CON-002
- Acceptance criteria:
  - Session open proves possession of the enrolled credential; replaying public certificate text is insufficient.
  - Enrollment/session traffic satisfies CON-001's passive/active LAN threat decision; a captured private key or bearer is not silently treated as protected by proof-of-possession alone.
  - Protected API requests present an expiring/revocable session credential and are rejected after expiry, close, or revoke.
  - Close requires authorization; “forget” revokes or explicitly offers local-only removal according to the frozen contract.
  - Existing device rows have an explicit safe migration/re-pair strategy.
- Verification: proof/replay negative tests, expiry/heartbeat/close/revoke tests, migration fixture, and loopback contract-fixture integration tests. IOS-002 separately owns client credential/profile/session presentation against the frozen interface; cross-branch integration reruns both suites.
- Baseline evidence: service compares only SHA-256 of supplied certificate PEM; ordinary API calls ignore session token.
- Completion evidence: 2026-12-06, V-RUST passed 122 tests. Both Apple platform contract test actions passed. Swift URLSession and CryptoKit, strict OpenSSL and the Rust TLS client verified the actual loopback HTTPS endpoint and CA. The Apple client enrolled, signed a challenge, accessed wardrobe data, renewed and closed its lease. Migration fixtures retained wardrobe rows and existing revoked devices.

### AUTH-003 — Protect server-rendered mutations against CSRF

- Status: `DONE` in SEC-048
- Owner: web security owner
- Affected paths: `src/web/mod.rs`, templates/forms, middleware/session code, web integration tests, security documentation
- Dependencies: AUTH-002
- Acceptance criteria:
  - Every state-changing HTML request requires the chosen authenticated operator context and valid CSRF proof.
  - Missing/invalid token and disallowed origin fail without mutation.
  - Cookie attributes, if used, are explicit and tested; safe same-origin forms continue to work.
  - Relevant response security headers are present without breaking local operation.
- Verification: focused positive/negative HTTP integration tests and browser form smoke once an interactive browser is available.
- Baseline evidence: no auth/CSRF middleware; browser-controller QA environmentally unavailable during audit.
- Completion evidence: 2026-12-06, V-RUST passed 129 tests. Twenty web tests verified per-session and pre-login tokens, Host/Origin checks and failure paths before mutation. Real Chrome DOM tests on disposable data passed login, JavaScript suggestion import, creation and PNG upload.

### SAFE-001 — Secure local storage and diagnostics

- Status: `DONE` in SEC-049
- Owner: server infrastructure owner
- Affected paths: `src/app/mod.rs`, `src/infra/trusted_device_authority.rs`, logging/server-info handlers, doctor checks, Unix-specific tests, docs
- Dependencies: AUTH-002
- Acceptance criteria:
  - New sensitive directories/files, including database, keys, logs, media, backups/exports, and analysis scratch, use restrictive modes on Unix; existing insecure installs are diagnosed and repaired only through a safe explicit action.
  - CA/device private keys are never returned or logged beyond the one contractually required enrollment step.
  - Server info omits absolute internal paths for ordinary clients; logs redact credentials/tokens and document retention.
  - Non-Unix behavior is explicit and does not break compilation.
- Verification: throwaway initialization mode assertions, doctor warnings, API snapshot, log redaction tests, full Rust gates.
- Baseline evidence: audited local key/database/log modes were `0644`; server info returns absolute paths.
- Completion evidence: 2026-12-06, V-RUST passed all 143 tests on integration, including five Unix storage tests. A disposable release CLI run confirmed private modes, read-only diagnosis, explicit repair, refusal of outside links, and recoverable offline CA rotation. The HTTP regression checks route names, whitelisted methods and stable error codes in operational logs.

### PATCH-001 — Implement tri-state updates consistently

- Status: `DONE` in SEC-053
- Owner: single contract owner through completion
- Affected paths: API/MCP update DTOs and handlers, service update inputs/logic, OpenAPI, Swift PATCH DTOs/forms, tests/docs
- Dependencies: AUTH-003, SAFE-001
- Acceptance criteria:
  - Omitted property preserves state, non-null property replaces it, explicit null clears a nullable property.
  - Non-nullable fields reject null with a stable validation error.
  - Items, trips, tags, and MCP equivalents follow the same rule.
  - Swift can encode all three states and UI exposes clearing where the field is editable.
- Verification: Rust table-driven contract/service tests, curl reproduction now clearing fields, shared Swift fixture encoding tests, OpenAPI parity gate.
- Baseline evidence: reproduced item PATCH retains `brand`/`notes` after explicit null.
- Completion evidence: 2026-12-06, V-RUST passed 151 tests. The REST/MCP matrix and SQLite tests cover absent/value/null, scoped packing entries and concurrent disjoint changes. An authenticated curl PATCH cleared brand and notes on the actual HTTPS listener. Chrome cleared a text field and an unchecked checkbox while preserving literal commas in a list. All four Apple builds passed, along with 22 Mac and 21 iOS XCTest cases.

### MEDIA-001 — Define and implement bounded media transfer

- Status: `DONE` in SEC-054
- Owner: server media owner, then Apple media owner after server contract passes
- Affected paths: API router/upload handler, media storage/service, configuration, OpenAPI/docs, Swift picker/uploader/progress/error UI, tests
- Dependencies: PATCH-001
- Acceptance criteria:
  - Explicit per-file/request/count/type policies support the documented photo/video use case or narrow the documentation honestly.
  - Oversize/unsupported requests return stable documented errors and do not leave files or rows.
  - Server and Apple client bound memory via streaming or temporary-file spooling and clean interrupted work.
  - Stored extension and served content type derive from verified allowlisted content, not an untrusted filename/MIME pair; active content cannot execute same-origin and responses apply the frozen `nosniff`/CSP/disposition policy.
  - Media downloads stream without loading the whole file; supported video responses implement documented Range/206 behavior for seeking.
  - Progress represents transferred bytes or is labeled honestly.
- Verification: just-under/at/over-limit tests, unsupported type, multi-file partial failure, interrupted request cleanup, memory-oriented stress bound, and shared Swift/iOS mocked UI tests. Native-Mac execution belongs to MAC-001/MAC-002.
- Baseline evidence: 1.9 MB JPEG returns 201; 2.2 MB returns 400 `INVALID_MULTIPART`; client constructs full in-memory bodies.
- Completion evidence: 2026-12-06, V-RUST passed 173 tests. Real chunked requests exercised inclusive budgets, interruption cleanup, unsupported legacy content and video 206/416. Chrome displayed the uploaded PNG and sought the MP4. A 64 MiB round trip preserved SHA-256 with 880 KiB of sampled RSS growth on upload. The production Swift client sent two staged files together over pinned HTTPS. All four Apple builds passed, plus 34 Mac and 32 simulator tests.

### TEST-APPLE-001 — Add executable Apple test targets

- Status: `DONE` in SEC-045
- Owner: Apple test-infrastructure owner; Xcode project has one owner
- Affected paths: Xcode project/schemes, new test source directories, shared JSON fixtures, test documentation
- Dependencies: CON-001
- Acceptance criteria:
  - A shared contract/model/networking test boundary runs unsigned on both an iOS simulator and native macOS without requiring unrelated app UI.
  - Initial coverage includes Codable fixtures, error-envelope decoding, date/enum/optional/null behavior, compatibility, and injectable transport seams; IOS-002 owns profile/retry behavior and MAC-001 owns app-level platform adapters.
  - `xcodebuild test` commands are stable and unsigned where possible.
- Verification: exact iOS simulator and native-macOS contract/model `xcodebuild test` commands exit 0 from clean `/tmp` DerivedData.
- Baseline evidence: current test command exits 66 because no test action exists.
- Completion evidence: 2026-12-06, both V-CONTRACT Xcode test commands exited 0 with three tests on each platform using fresh DerivedData. The same canonical fixture directory is copied into the test bundle. Both unsigned iOS app builds, project/scheme lint and Rust checks passed.

### MAC-001 — Establish the native macOS baseline

- Status: `DONE` in SEC-051
- Owner: macOS owner; Xcode project changes coordinated by Apple integrator
- Affected paths: `Features/Connection/ConnectionViewModel.swift`, `Features/Items/CreateItemView.swift`, new platform adapters, macOS tests/docs; project/settings changes are requested and applied only by the coordinator
- Dependencies: CON-002
- Acceptance criteria:
  - Debug and Release unsigned native macOS builds pass without compiling UIKit.
  - Device name, clipboard, transport labels, lifecycle, and picker behavior use explicit platform adapters without changing iOS behavior.
  - Shared connection state does not assume a physical iPhone, and editing an unsaved URL has no network side effect; macOS-specific URL help and product naming are correct.
  - Mac platform-adapter tests pass; MAC-002 owns authenticated loopback integration and full required-feature reachability after AUTH-002, IOS-002, and MEDIA-001 integrate.
- Verification: generic macOS Debug/Release builds, macOS platform-adapter tests, Swift compile checks, and iOS regression builds. Built entitlements and live authenticated loopback behavior are verified by REL-001/MAC-002 after coordinator-owned project changes.
- Baseline evidence: build exits 65 on UIKit imports; loopback is rejected for any non-simulator; outgoing networking is disabled.

## P1 tasks
- Completion evidence: 2026-12-06, V-RUST, all four V-APPLE-BUILD commands and V-CONTRACT exited 0 on integration. Native macOS passed ten tests, and iOS passed nine. Component Swift type checks passed on both SDKs; the platform-specific test exercises the bounded JPEG/PNG file fallback.

### DATA-001 — Normalize foreign-key and missing-resource errors

- Status: `DONE` in SEC-055
- Owner: server service owner
- Affected paths: `src/services/mod.rs`, repository queries as needed, API/MCP error mapping, tests/docs
- Dependencies: MEDIA-001
- Acceptance criteria: validate referenced item/location/parent/trip/tag resources; return frozen 400/404/409 semantics rather than database 500; preserve race-safe FK handling.
- Verification: create/update/move tests for valid, absent, malformed, and concurrently deleted references across API and MCP.
- Baseline evidence: item `current_location_id` and location `parent_id` can reach SQLite FK errors mapped to 500.
- Completion evidence: 2026-12-06. V-RUST passed all 184 tests, V-CLI, OpenAPI JSON and V-DOC-DIFF passed. Twenty-five additional real REST/MCP stress runs completed 200 overlapping reference writes/deletes with no internal errors or dangling rows. The large-file load fixture now renews its synthetic 90-second lease while transferring.

### DATA-002 — Enforce nested-resource ownership and affected rows

- Status: `DONE` in SEC-056
- Owner: server repository owner
- Affected paths: `src/repositories/sqlite.rs`, service/API/MCP tests
- Dependencies: DATA-001
- Acceptance criteria: trip-item update/delete verifies both parent and child; unknown/already-closed sessions follow contract; no false 204 or unrelated reload error.
- Verification: wrong-parent, missing-child, repeat-delete/close, and happy-path tests assert rows and error envelopes.
- Baseline evidence: affected-row counts are ignored in audited trip-item/session mutations.
- Completion evidence: 2026-12-06. V-RUST passed all 187 tests, V-CLI, the contract JSON and documentation checks passed. Real REST/MCP wrong-parent, missing child/parent, repeated delete and successful changes preserved unrelated rows. Concurrent close had exactly one winner. A repeat close returned 401 SESSION_CLOSED and left the first end reason intact.

### DATA-003 — Make media metadata/file mutations failure-safe

- Status: `DONE` in SEC-057
- Owner: server media/persistence owner
- Affected paths: service, repository, media storage, tests and recovery docs
- Dependencies: DATA-002
- Acceptance criteria: upload/delete failures cannot silently orphan or lose the only copy; multi-file behavior is explicitly atomic or returns per-file outcomes with deterministic cleanup; recovery is idempotent.
- Verification: injected DB/filesystem failures at every boundary, restart cleanup/reconciliation, and row/file assertions.
- Baseline evidence: current create writes file before row; delete removes row before file; compensation is absent.
- Completion evidence: 2026-12-06. V-RUST passed all 206 tests, V-CLI, OpenAPI syntax and documentation checks passed at 4f0b0f3. The ten real restart/DB-failure cases passed in ten repeated runs. Migration 5 to 6 retained existing shared paths. Synthetic cases included file replacement, active writers, Unicode aliases, partially published batches, committed witnesses, private caption spools and a second restart. Windows file-handle identity type-checked with Rust 1.95.0.

### DATA-004 — Validate actual calendar dates

- Status: `DONE` in SEC-058
- Owner: server service owner
- Affected paths: date normalization/validation, API/MCP tests/docs; dependency change only if separately approved
- Dependencies: DATA-003
- Acceptance criteria: valid ISO dates round-trip; impossible dates and invalid leap days fail consistently; optional clear behavior follows PATCH-001; trip start/end dates also enforce format and documented chronological ordering.
- Verification: boundary table tests and API/MCP error fixtures.
- Baseline evidence: validation checks only character/position shape.
- Completion evidence: 2026-12-06. All 214 Rust tests, locked Clippy/build, formatter, V-CLI, OpenAPI syntax and V-DOC-DIFF passed. Both REST/MCP calendar tests exercised leap centuries, true month lengths, same-day and merged trip ranges, nullable PATCH and historical independent repairs. Authenticated browser forms and both fake Codex and pasted suggestions agreed on date validation.

### WEB-001 — Preserve actionable web errors without leaking internals

- Status: `DONE` in SEC-059
- Component: server/web
- Owner: web behavior owner
- Affected paths: `src/web/mod.rs`, affected templates, focused web integration tests, operator docs
- Dependencies: DATA-004
- Acceptance criteria: expected not-found/validation/conflict/service failures render stable status and useful form feedback instead of a bare 500; unexpected API/web failures log a sanitized root cause with request correlation while client output remains redacted; `/`, `/status`, and other ordinary pages do not expose absolute data paths or sensitive operational summaries.
- Verification: table-driven handler/form tests for valid and expected failure paths, redaction snapshots, and interactive browser form smoke when the browser controller is available.
- Baseline evidence: web service failures generally collapse through `internal_error_status`; home/status expose local path or operational details.
- Completion evidence: 2026-12-06. V-RUST passed all 219 tests, V-CLI, OpenAPI syntax and documentation checks passed. The real Chrome test on disposable port 18792 corrected an invalid trip date after a correlated 400, persisted exactly one trip, and verified the 404 and private status/dashboard. The real router proved 409 and correlated safe SQLite 500 for both HTML and JSON. Repeated status views made zero Codex calls.

### ANALYZE-001 — Bound Codex analysis work and clean scratch data

- Status: `DONE` in SEC-060
- Component: server/Codex integration
- Owner: server analysis owner
- Affected paths: `src/infra/codex_item_analyzer.rs`, analysis API/status call sites, configuration, focused process/scratch tests, docs
- Dependencies: WEB-001
- Acceptance criteria: analysis has explicit timeout and concurrency limits, rejects overload with a stable error, cancels/reaps child processes, and removes image/schema/result scratch artifacts after success/failure/cancellation and safe startup recovery; its least-privilege sandbox/environment and untrusted-image prompt-injection/data-read boundary are threat-modeled and tested without real credentials; protected status rendering does not run a fresh Codex login check per request.
- Verification: fake local analyzer process tests for success/timeout/cancel/concurrency, scratch-directory assertions, process-reaping check, and repeated status requests proving no external command invocation.
- Baseline evidence: current analyzer has no timeout/concurrency cap or scratch cleanup; unauthenticated analysis can spawn local Codex, and `/status` runs doctor/login checks on every GET.
- Completion evidence: 2026-12-06. V-RUST passed 245 normal Rust tests. The two optional tests passed explicitly, including the production 60-second timeout (60.87s) and the no-model, empty-home Codex 0.174.0 filesystem and network probe on macOS (three successive runs). Paired HTTP and local MCP exercised overload, cancellation, cleanup, subprocess trees, strict CLI and manual import under load. V-CLI, OpenAPI and documentation checks passed. The Apple release verifier passed all four builds, both hostless suites passed (48 macOS, 43 iOS) and all three simulator UI tests passed. Windows process and policy helpers cross-compiled; their native runtime requires Windows.

### BACKUP-001 — Prove snapshot-consistent backup and export

- Status: `DONE` in SEC-061
- Owner: server persistence owner
- Affected paths: `src/app/mod.rs`, repository/export helpers, integration tests, operator docs
- Dependencies: BASE-002, MEDIA-001
- Acceptance criteria: backup uses a supported SQLite snapshot/backup mechanism; export has a documented consistency boundary; concurrent-write fixtures remain valid and `doctor`/integrity checks pass; media exclusion remains explicit.
- Verification: fresh/active-WAL/concurrent-write tests, `PRAGMA integrity_check`, count/content assertions, restore-to-throwaway validation.
- Baseline evidence: idle one-item copy was intact, so failure is not claimed; implementation uses `fs::copy` and consistency under concurrent writes is unproven.
- Completion evidence: 2026-12-06, V-RUST passed 177 tests. The four backup/WAL cases passed in five consecutive runs after the descriptor-lock correction. A Release CLI produced validated 0600 database and JSON artifacts during active WAL writes. Restoring to a separate disposable directory passed doctor, foreign-key and integrity checks.

### IOS-001 — Correct item/detail/navigation state

- Status: `DONE` in SEC-062
- Owner: iOS feature owner
- Affected paths: item views/view models/navigation and focused tests
- Dependencies: IOS-002, MEDIA-001
- Acceptance criteria: list reflects create/edit/delete after returning; item data remains visible when media fetch fails with a separate media error; dead selected state is removed or wired; cancellation prevents stale responses winning.
- Verification: deterministic view-model/navigation tests and iOS simulator UI smoke against mocked transport.
- Baseline evidence: detail/media share one failure block and selected/list state is stale/incomplete.
- Completion evidence: 2026-12-06. V-CONTRACT and V-APPLE-BUILD passed. Forty native macOS and 38 iOS simulator XCTest cases passed, including six deterministic state races. The iPhone 18 Pro iOS 27 UI scenario passed through create, media failure, edit, return and confirmed delete with synthetic credentials. The local verification harness also passed its injected failure tests.

### IOS-002 — Harden connection, profiles, and session recovery

- Status: `DONE` in SEC-050
- Owner: shared Apple transport owner
- Affected paths: `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS/Networking/APIClient.swift`, Keychain/profile/session services, iOS-owned connection tests/docs; no API models, Xcode project, or MAC-001-owned view files
- Dependencies: CON-002
- Acceptance criteria: only HTTP(S) host URLs with safe components are accepted; credentials are bound per server/profile; session presentation, bounded retry/backoff, cancellation, expiry, and terminal recovery follow the frozen contract; stable error codes drive transport outcomes without English-message matching.
- Verification: URL table tests, rapid-cancellation tests, multi-profile Keychain tests, mocked session expiry/recovery tests, and frozen contract fixtures. Loopback interoperability is rerun after AUTH-002 integrates.
- Baseline evidence: arbitrary schemes/components accepted, work can trigger on typing, one immediate retry, fixed Keychain account.
- Completion evidence: 2026-12-06, V-RUST, all four V-APPLE-BUILD commands and V-CONTRACT exited 0 on integration. Native macOS passed eighteen tests, and iOS passed seventeen. The real URLSession loopback test accepted the pinned CA and refused a wrong pin before transmitting any HTTP data. The authenticated loopback integration repeats after AUTH-002, as specified above.

### IOS-003 — Finish bounded media UX

- Status: `DONE` in SEC-063
- Owner: iOS media owner
- Affected paths: item media picker/uploader/view models and tests/docs
- Dependencies: IOS-002, MEDIA-001
- Acceptance criteria: selection/load/upload failures are per-file and visible; client preflights known contract limits; transfer avoids aggregate full-memory bodies; cancellation and byte progress are correct.
- Verification: mock upload stream tests, picker failure/cancel tests, over-limit UI test, multi-file partial outcome test.
- Baseline evidence: picker failures silently skip and progress counts files while bytes are fully buffered.
- Completion evidence: 2026-12-06. Five new model/transport tests and the three simulator UI tests passed, including a mixed valid/oversized/unsupported selection, cancellation and re-selection. The final merged Apple component passed all four unsigned builds and 48 native Mac and 43 iOS hostless tests. A lost response after handing bytes to the server is shown as unconfirmed.

### MAC-002 — Complete the documented Mac companion subset

- Status: `DONE` in SEC-064
- Owner: macOS feature owner
- Affected paths: macOS-specific UI/adapters/tests/docs; shared files only through Apple integrator
- Dependencies: MAC-001, IOS-002, MEDIA-001
- Acceptance criteria: every PLAT-001 required capability is reachable and platform-appropriate; keyboard/window/clipboard behavior is tested; no iOS-only label appears; backend remains canonical.
- Verification: Mac unit/UI tests plus manual throwaway loopback checklist recorded in the plan.
- Baseline evidence: no functioning or documented Mac surface exists today.
- Completion evidence: 2026-12-06. All four unsigned Apple builds and hostless XCTest passed, 43 native Mac and 38 iOS. The private AppKit window rendered each of the three real tabs in both connection states. Nineteen operations including signed session, both suggestion paths, media, tag and item actions succeeded against a disposable Rust loopback server. Dedicated menu, window and clipboard tests passed.

### QA-001 — Add a fail-fast local verification harness

- Status: `DONE` in SEC-052
- Owner: quality/infrastructure owner
- Affected paths: a new repository-local script under `scripts/`, script-focused tests or shell validation, and its narrow usage documentation; no CI workflow, lockfile, shared contract, Xcode project, root ledger, or production source
- Dependencies: CON-002
- Acceptance criteria: one non-deploying fail-fast command runs the frozen Rust, contract, and unsigned Apple contract/model gates with `--locked` Cargo operations, fresh throwaway data/DerivedData, reliable cleanup, and no real credentials/services; it preserves exact component diagnostics and is safe in a parallel worktree.
- Verification: `bash -n scripts/verify_local.sh`, a focused failure-propagation/cleanup self-test documented by the task, and `scripts/verify_local.sh`; the exact filename may change only in the accepted task plan before implementation.
- Baseline evidence: exact commands exist only as repeated documentation blocks; no repository-local gate runner or CI exists.
- Completion evidence: 2026-12-06, V-QUALITY plus `scripts/test_verify_local.sh` passed. Both induced task failures preserved their exit codes and removed only the test-owned simulator and temporary files.

### REL-001 — Establish Apple release readiness without deploying

- Status: `DONE` in SEC-065
- Owner: Apple release owner; project/settings have one owner
- Affected paths: Xcode settings, entitlements, asset catalogs, privacy manifest if required, release docs; no credentials
- Dependencies: MAC-002, IOS-001, IOS-002, IOS-003
- Acceptance criteria: support/deployment policy documented; Debug/Release Info.plists and entitlements contain required local-network behavior; app icons compile; personal team is not required for unsigned validation; identifiers/names are intentional; archive validation commands are documented but no upload occurs.
- Verification: unsigned iOS device/simulator and macOS Release builds, `plutil`/`codesign -d --entitlements :-` artifact inspection where applicable, Assets.car/icon check, privacy checklist.
- Baseline evidence: 26.5 targets, hardcoded team, missing built ATS key, empty icon catalog, no Mac entitlement/release policy.
- Completion evidence: 2026-12-06. scripts/verify_apple_release.sh exited 0 on Xcode 27.2 (27B52). Four unsigned products contained the original bundle ID, neutral display name, nested local-network ATS allowance, usable icons and privacy manifest. Two disposable ad-hoc Mac products passed effective entitlement checks. V-CONTRACT passed 48 native and 43 simulator tests, and all three iOS UI scenarios passed. No archive or distribution action was run.

### CI-001 — Add security, dependency, coverage, and contract maintenance gates

- Status: `DONE` in SEC-066
- Owner: repository/tooling owner
- Affected paths: CI/workflow config, Cargo policy files, scripts/docs
- Dependencies: QA-001, REL-001, ANALYZE-001, BACKUP-001
- Acceptance criteria: pinned vulnerability/license checks, history-aware secret scan, dependency update policy, coverage reporting/threshold decision, contract parity, migration fixtures, and Apple tests run on appropriate trusted runners; failures are actionable and no deployment step exists.
- Verification: local tool invocations where available plus CI dry-run/lint. An observed hosted run is required before DONE, but pushing or triggering it requires explicit user authorization; without that authority the task remains `BLOCKED` with local evidence intact.
- Baseline evidence: audit/security/coverage tools and CI configuration absent.
- Completion evidence: 2026-12-06. `scripts/verify_ci.sh lint`, `scripts/verify_ci.sh rust`, `scripts/verify_local.sh` and `scripts/verify_apple_release.sh` exited 0. The complete [hosted Verify run](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47697193409) on 883b3eb passed Linux in 6m22s with 91.60% Rust line coverage, Apple in 9m19s with 48 native, 43 iOS contract and three UI tests, and Windows in 2m56s with the native process-tree regression. Both local platforms passed 246 ordinary Rust tests and the separate production-deadline probe. macOS line coverage was 91.65%. The history, RustSec, license, source, migration and OpenAPI checks passed.

### DOC-001 — Reconcile user/operator/developer documentation

- Status: `DONE` in SEC-067
- Owner: documentation integrator
- Affected paths: README, `docs/API.md`, `docs/MCP.md`, `docs/CODEX_SETUP.md`, `docs/IOS.md`, Mac docs, `docs/TAGS.md`, scoped AGENTS files
- Dependencies: CI-001
- Acceptance criteria: commands contain no ellipses or machine-specific paths; API/tag/session/suggestion/auth/media semantics match tests; current iOS/macOS scope is explicit; future work is labeled; setup guidance is consistent.
- Verification: link/path scan, command smoke on a clean throwaway root, contract-doc comparison, `git diff --check`.
- Baseline evidence: stale/malformed API sections, local links, placeholder commands, and no Mac docs.
- Completion evidence: 2026-12-06. V-DOC-DIFF and the staged-tree guide checks exited 0 for 19 documents, 117 local links, 51 anchors, 51 Bash blocks, 33 JSON blocks, one TOML block and four shell scripts. The Release binary matched all 43 documented HTTP operations across 29 path patterns and all 26 MCP tools. The exact operator and combined HTTP/MCP smoke blocks passed on port 18787. A fresh data directory passed enrollment, CLI diagnostics, backup, export and SQLite snapshot recovery. Final `scripts/verify_local.sh` exited 0 with 246 ordinary Rust tests and 48 native macOS, 43 iOS contract and three UI tests. The three pre-existing working edits were preserved.

## P2 tasks requiring a product or maintenance decision

Each deferred card below names the exact verification profile it would use if promoted. The concrete commands for that profile remain defined above in “Exact verification command profiles” and in the verification/parallelization matrix.

### DEP-001 — Deliberate dependency and package-metadata maintenance

- Status: `DEFERRED`
- Component: server/dependencies
- Owner: server maintenance owner
- Affected paths: `Cargo.toml`, `Cargo.lock`, compatibility tests/docs
- Dependencies: CI-001
- Acceptance criteria: decide `publish = false`, license/repository metadata, and minimum Rust; update one compatible dependency group at a time with full gates and behavior-specific tests.
- Verification: V-RUST, V-CONTRACT, and V-CI, plus dependency diff/reverse-tree review, vulnerability/license gates, and focused compatibility tests.
- Baseline evidence: dry run proposes 39 compatible lock updates; direct-major currency is environmentally unverified because `cargo outdated` is unavailable. No upgrade is currently justified as a P0 fix.

### DISC-001 — Add Bonjour discovery

- Status: `DEFERRED`
- Component: Apple/networking
- Owner: shared Apple transport owner
- Affected paths: Apple discovery/profile services, platform permissions/entitlements, connection UI, tests/docs
- Dependencies: REL-001
- Acceptance criteria: product decision defines advertised service, trust implications, fallback manual URL, permissions, and iOS/macOS UX.
- Verification: V-CONTRACT and V-APPLE-BUILD, plus mocked discovery lifecycle tests and an explicitly authorized throwaway live-LAN smoke on both platforms.
- Baseline evidence: docs explicitly say Bonjour is absent.

### SCAN-001 — Implement live NFC/QR scanning

- Status: `DEFERRED`
- Component: Apple/tags
- Owner: Apple tag-scanner owner
- Affected paths: `Features/Tags/`, `Services/TagScannerService.swift`, entitlements/privacy text, tests/docs
- Dependencies: REL-001
- Acceptance criteria: select supported tag technologies and devices, preserve manual resolve, add entitlements/privacy text and hardware-capable tests; never simulate success in production UI.
- Verification: V-CONTRACT and V-APPLE-BUILD, plus simulator unsupported-path tests, approved hardware tests, and manual resolve regression.
- Baseline evidence: current scanner abstraction explicitly throws unsupported and docs label it future work.

### PARITY-001 — Expand Apple clients to locations/trips/full parity

- Status: `DEFERRED`
- Component: Apple/product
- Owner: product owner plus Apple architecture owner
- Affected paths: platform decision record, feature views/view models, shared API consumption, tests/docs
- Dependencies: MAC-002
- Acceptance criteria: a product-approved platform matrix defines which backend features are valuable on each platform before paths or APIs expand.
- Verification: V-CONTRACT, V-APPLE-BUILD, and V-DOC-DIFF, plus trace every approved capability to an existing backend contract, reachable UI, and platform tests.
- Baseline evidence: existing docs promise a companion subset, not full web parity.

### CACHE-001 — Add a non-authoritative offline cache

- Status: `DEFERRED`
- Component: Apple/persistence
- Owner: shared Apple persistence owner
- Affected paths: new client cache layer, profile lifecycle, tests/privacy docs; backend contracts only if explicitly approved
- Dependencies: MAC-002
- Acceptance criteria: conflict, invalidation, privacy, schema migration, and eviction behavior are designed; backend remains canonical and offline mutations do not silently fork truth.
- Verification: V-CONTRACT and V-APPLE-BUILD, plus offline/reconnect/invalidation/migration tests and proof that server responses overwrite cache authority safely.
- Baseline evidence: current in-memory client state is architecturally consistent, though not offline-capable.

### MEDIAUX-001 — Add thumbnails and media previews

- Status: `DEFERRED`
- Component: Apple/media
- Owner: Apple media UX owner
- Affected paths: item media views, cache/thumbnail helpers if approved, platform tests/docs
- Dependencies: IOS-003, MAC-002
- Acceptance criteria: size/caching/privacy policy and platform UI are approved; tests cover unsupported/corrupt media.
- Verification: V-CONTRACT and V-APPLE-BUILD, plus corrupt/unsupported/large-media fixtures, cache privacy/lifecycle tests, and iOS/macOS UI smoke.
- Baseline evidence: current clients manage media metadata/uploads but do not provide rich previews.

### BACKUP-002 — Add media-inclusive backup and restore

- Status: `DEFERRED`
- Component: server/operator
- Owner: server persistence owner
- Affected paths: CLI/app backup and restore code, archive format/migrations, integration tests/operator docs
- Dependencies: BACKUP-001
- Acceptance criteria: archive format, versioning, validation, collision/recovery, encryption decision, and non-destructive restore workflow are specified and tested.
- Verification: V-RUST and V-CLI, plus fresh and prior-version round trips in throwaway roots, corrupt/partial archive rejection, collision tests, and doctor/integrity checks.
- Baseline evidence: current documented product intentionally requires separate media-tree copy.

### HARDEN-001 — Evaluate mTLS or on-device key generation

- Status: `DEFERRED`
- Component: shared security
- Owner: security architecture owner
- Affected paths: security decision record, trusted-device authority, API transport, Apple Keychain/network stack, migrations/tests/docs
- Dependencies: AUTH-002
- Acceptance criteria: threat model demonstrates benefit beyond the implemented P0 server-authenticated/proof/session layer; migration and platform support are specified before protocol changes.
- Verification: V-RUST, V-CONTRACT, and V-SECURITY-REPRO, plus protocol threat review, downgrade/replay tests, credential-migration fixture, and both-platform transport tests.
- Baseline evidence: connection docs explicitly describe these as future refinements.

### A11Y-001 — Expand accessibility and localization coverage

- Status: `DEFERRED`
- Component: Apple/UI
- Owner: Apple UX owner
- Affected paths: SwiftUI views/resources, UI tests, accessibility/localization docs
- Dependencies: REL-001
- Acceptance criteria: approved language/accessibility targets, VoiceOver/keyboard/Dynamic Type test matrix, and UI coverage pass on both required platforms.
- Verification: V-APPLE-BUILD, plus accessibility audit and iOS Dynamic Type/VoiceOver plus macOS keyboard/VoiceOver test evidence on discovered destinations.
- Baseline evidence: no dedicated accessibility or localization suite exists.

### CONF-001 — Remove the external-route assumption from LAN discovery

- Status: `DEFERRED`
- Component: server/configuration
- Owner: server configuration owner
- Affected paths: `src/config.rs`, configuration tests, operator/networking docs
- Dependencies: DOC-001
- Acceptance criteria: LAN address discovery is offline-safe or the external route probe is explicitly configurable/disabled with deterministic fallback behavior.
- Verification: V-RUST and V-CLI, plus offline/no-default-route/multiple-interface tests and loopback/LAN URL output assertions without contacting a production service.
- Baseline evidence: `discover_lan_ip` uses a hardcoded UDP connect to `8.8.8.8:80` as a route-selection probe, an undocumented local-first assumption.

### CLEAN-001 — Verify or remove unused public library surfaces

- Status: `DEFERRED`
- Component: server/maintenance
- Owner: server maintenance owner
- Affected paths: `src/app/mod.rs`, `src/infra/media_storage.rs`, `src/repositories/sqlite.rs`, focused tests/docs
- Dependencies: DOC-001
- Acceptance criteria: each currently uncalled public symbol is either exercised by an approved external/library use with a contract test or removed/narrowed without changing production behavior.
- Verification: V-RUST and V-DOC-DIFF, plus `rg` call-site audit, public API diff, and any retained intent documented near the owning module.
- Baseline evidence: no repo call sites were found for `ServePlan`/`plan_serve`, `MediaStorage::absolute_path`, or `get_trusted_device_by_fingerprint`; public library visibility prevents ordinary dead-code warnings.

## Task selection rule

The next implementation completion unit is not chosen by convenience. Select the first ready milestone from `EXECUTION_PLAN.md`, claim every single-owner path, add exactly one matching `SEC-XXX` section to `TODO.md`, and follow `PLANS.md`. Execute its linked tasks in dependency order. A dependent task remains blocked even if its code change appears small. Except for AUD-001, do not mark linked tasks `DONE` until completion evidence is recorded on the final revision and the milestone SEC section has moved to `IMPLEMENTED.md`.
