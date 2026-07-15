# Repository completion execution plan

- Status: `READY`
- Tasks: all non-deferred tasks in `TASKS.md`
- Owner: completion coordinator; milestone owners are assigned below
- Branch/worktree: integration on `completion/integration`; later component worktrees branch only where this plan permits
- Created: 2026-07-15
- Last updated: 2026-07-15
- First implementation unit: `SEC-045 — Stabilize shared API contracts`

## Purpose and observable result

This plan turns the audited repository into an independently verifiable local-first wardrobe system with:

- one canonical Rust service layer for web, JSON API, MCP, iOS, and native macOS;
- an effective local authorization boundary rather than cosmetic pairing state;
- stable, tested Rust/OpenAPI/MCP/Swift contracts;
- bounded and failure-safe media handling;
- correct persistent mutations and snapshot behavior;
- tested iOS and native macOS companion clients for an explicitly agreed feature subset;
- reproducible build, lint, test, security, documentation, and unsigned release gates.

The result does not deploy anything, contact a production service, add a second source of wardrobe truth, or automatically expand into full Apple feature parity. Bonjour, live scanning, offline caching, media-rich UX, mTLS/on-device key generation, full backup/restore, major dependency upgrades, and extended localization/accessibility remain deferred unless separately approved.

## Context and orientation

The single binary enters through `src/main.rs` and `src/cli.rs`. HTTP routes in `src/web/mod.rs` and `src/api/mod.rs`, plus tools in `src/mcp/mod.rs`, call `WardrobeService` in `src/services/mod.rs`; persistence is primarily `src/repositories/sqlite.rs`, migrations, and filesystem media under `src/infra/`. That service boundary is preserved.

The Apple source is one SwiftUI target under `ios/MyWardrobeHelperiOS/`. It builds for iOS, declares native macOS, and currently fails on Mac. It consumes the JSON API through Swift Codable models and `APIClient`; it must not acquire independent business rules or authoritative persistence.

Current gate evidence is in `PROJECT_AUDIT.md`. The most important current failures are:

- Clippy exit 101 with three diagnostics;
- anonymous LAN data and mutation routes despite pairing/session UX;
- explicit-null PATCH values do not clear fields;
- approximately 2 MiB multipart requests fail with an undocumented 400;
- Apple test action exit 66 because no tests exist;
- native macOS build exit 65 on UIKit imports.

`TASKS.md` defines acceptance at task granularity. This file owns ordering, critical dependencies, path ownership, parallelization, rollback, and phase gates. Milestone owners create/update the matching living plan under `plans/` only if this repository-wide narrative is insufficient; every such plan follows `PLANS.md`.

## Dependencies and path ownership

### Dependency graph

```text
M0 AUD-001 documentation checkpoint
        |
        v
M1 SEC-045 shared contracts
   BASE-001 -> BASE-002 -> PLAT-001 -> CON-001 -> TEST-APPLE-001 -> CON-002
                                                                         |
                                                                         v
M2 AUTH-001 -> AUTH-002
                  |
        +---------+---------+
        |                   |
        v                   v
   AUTH-003              SAFE-001
        +---------+---------+
                  |
                  v
M3 PATCH-001 -> MEDIA-001
                  |
   +--------------+-----------------------------------------------+
   |                              |                                |
   v                              v                                v
M4 MAC-001 -> M6 IOS-002       M5 DATA-001 -> DATA-002         BACKUP-001
                  |                                |                |
        +---------+---------+                      v                |
        |         |         |                   DATA-003             |
        v         v         v                      |                |
    IOS-001   IOS-003   MAC-002                     v                |
        +---------+---------+                   DATA-004             |
                  |                                |                |
                  v                                v                |
           M7 REL-001                         WEB-001               |
                                                   |                |
                                                   v                |
                                              ANALYZE-001            |
                  |                                |                |
                  +----------------+---------------+----------------+
                                   |
                                   v
                             CI-001 -> DOC-001
```

No dependent Apple feature branch starts from a merely documented contract. CON-002, AUTH-002, PATCH-001, and MEDIA-001 must pass their shared fixtures before those consumers split.

### Single-owner paths

| Path or interface | Single owner while active | Reason |
|---|---|---|
| `src/api/mod.rs`, API DTOs/error envelope | M1 shared-contract owner; security integrator after handoff | Central route and wire contract; high conflict and security risk |
| `src/mcp/mod.rs` and MCP schemas | M1 shared-contract owner | Must match service/API semantics |
| `openapi/openapi.json`, shared contract fixtures, `docs/API.md`, `docs/MCP.md` | M1 shared-contract owner | One atomic schema source/change set |
| Swift `Models/APIModels.swift` and `Networking/APIClient.swift` | M1 shared-contract owner; Apple transport integrator after handoff | Shared iOS/macOS wire behavior |
| `src/services/mod.rs` | Server service owner | Monolithic business-rule file; parallel edits are unsafe |
| `src/repositories/sqlite.rs` and new migrations | Persistence owner | Transaction/schema ordering and data safety |
| Existing migration files | Nobody | Shipped migrations are immutable |
| Xcode `project.pbxproj`, schemes, entitlements, assets | Apple project integrator | Merge-sensitive generated-style structure and signing/platform behavior |
| Shared Swift app/navigation/model/service files | Apple integrator until MAC-001 creates boundaries | Currently one target and shared compilation unit |
| `TODO.md`, `IMPLEMENTED.md`, root README/status, task/plan ledgers | Completion coordinator | SEC numbering and status must not diverge |

An owner may delegate read-only review, but only the named owner edits these paths in that milestone. During M1, “M1 shared-contract owner” is one owner across every Rust, OpenAPI, MCP, fixture, Swift model/transport, and Apple test-metadata path in the table; the later role names apply only after the documented handoff.

Shared-path handoff is sequential: the M1 contract owner exclusively owns OpenAPI, Rust/MCP wire declarations, fixtures, `APIModels.swift`, `APIClient.swift`, and Apple test metadata until SEC-045 integrates. M2's security integrator may then edit only the authenticated runtime portions of `APIClient.swift` against the frozen fixtures; model/schema changes reopen M1. M3's PATCH/media runtime owner implements the frozen shapes without changing them. After M3, IOS-002's shared Apple transport owner receives `APIClient.swift`; feature worktrees receive only platform-specific/view-model paths. The Xcode project remains with the Apple project integrator throughout.

### Safe worktrees

- M0 is documentation-only on `completion/integration`.
- M1 is single-owner. Contract, fixture, shared Swift, and Xcode test-target paths must not be split across worktrees.
- M2 after AUTH-002: `SAFE-001` filesystem-mode work confined to `src/app/` and `src/infra/` may run beside web-template CSRF work, but API redaction is a sequential contract-owner substep; `src/api/mod.rs`, `src/services/mod.rs`, and migrations remain with the auth integrator.
- M3 PATCH and media touch the same large API/service/Swift transport files. Execute them sequentially against the frozen M1 interface.
- M4 and M5 may start from the same post-M3 integration commit because Apple platform paths and the server correctness chain are disjoint. BACKUP-001 may also branch only if confined to `src/app/` and a new disjoint helper.
- M5 DATA-001 through DATA-004, WEB-001, and ANALYZE-001 run sequentially because service/repository/API/web paths can overlap. If BACKUP-001 needs repository/service files, serialize it with that chain.
- M6 after MAC-001: shared transport/profile work (IOS-002) completes first. Then iOS-only item/media files and newly isolated macOS-only UI/adapters may run in separate worktrees. The Apple integrator alone edits frozen shared models, app navigation, schemes, entitlements, and `project.pbxproj`.
- M7 begins with REL-001 after M6. CI-001 runs only after REL-001, server analysis, and backup branches integrate; DOC-001 runs last.

Every worktree begins from the same milestone integration commit and records its exact base. If a frozen contract changes, dependent worktrees stop and rebase only after the contract owner updates fixtures and the decision log.

## Contract and compatibility decisions

The following constraints are fixed for planning. M1 turns the unresolved details into reviewed, testable contract decisions before behavior changes.

1. `/api/v1` remains the compatibility boundary. Breaking changes require either an explicit v1 migration window or a new version; accidental drift is forbidden.
2. The existing shared SwiftUI target is the default path to native macOS. A second target is not created unless PLAT-001 demonstrates that shared-target constraints make the required subset unsafe or unmaintainable.
3. iOS and macOS receive the same required companion subset unless PLAT-001 documents a platform exception. Full web parity is not inferred.
4. Pairing must be authorized by the local operator, session creation must prove credential possession, and ordinary protected requests must use the resulting revocable session context.
5. The plan does not preselect mTLS or on-device key generation. The smallest protocol satisfying proof, expiry, revocation, replay resistance, and local operation wins after review.
6. Web mutation authentication and CSRF are distinct requirements; satisfying one does not waive the other.
7. PATCH uses three states for nullable properties: missing preserves, value replaces, explicit null clears. Non-nullable properties reject null.
8. Errors retain stable machine code, human message, optional structured details, and request ID. Apple code does not branch on English text.
9. Media limits and supported types/counts are explicit contract values, not framework defaults. Both sides bound memory and define partial-failure behavior.
10. The backend remains canonical. Apple profile/Keychain state may identify a server and credential but may not become wardrobe truth.
11. Both item-suggestion flows remain supported and validated by the service layer.
12. SQLite backup remains database-only unless BACKUP-002 is separately approved; BACKUP-001 still requires snapshot consistency.
13. Existing v1 collection responses remain explicitly unpaginated during M1 because that is the only behavior consumed by the current clients. M1 fixtures document that absence of pagination; any later pagination must be backward-compatible and additive or use a new version rather than silently changing the v1 response shape.

Existing trusted-device compatibility is unresolved until M1. If the selected proof mechanism cannot safely reuse existing generated credentials, the conservative behavior is an explicit re-pair migration with clear operator messaging, not silent acceptance of the old replayable flow.

## Implementation narrative

### M0 — Validate and checkpoint the audit

Task: AUD-001. This is the documentation-only checkpoint created by Prompt 1. It changes no production source, has the explicit governance exception in `TASKS.md`, and does not consume an SEC number.

M0 acceptance is the documentation-only commit on `completion/integration`, exact evidence for all safe baseline checks, an internally consistent acyclic task graph, and no unrelated path.

### M1 — Stabilize shared API contracts

Tasks, in order: BASE-001, BASE-002, PLAT-001, CON-001, TEST-APPLE-001, and CON-002. Completion unit: `SEC-045 — Stabilize shared API contracts`.

The milestone starts with the three already identified mechanical Clippy fixes and toolchain pin so contract changes can be judged against a green mandatory Rust gate. Those are the only non-contract code edits permitted and must not change behavior. The Apple architecture owner then records the shared iOS/native-macOS model boundary and support matrix. One contract owner freezes canonical routes/methods, authorization requirements, identifiers, dates, enums, optional/required/null semantics, validation/error/status rules, media declarations, versioning, and backward compatibility.

The same owner adds deterministic fixtures and aligns Rust wire DTOs, OpenAPI, MCP schemas, and shared Swift Codable/networking models. Tests cover encoding, decoding, required/optional/null values, stable error envelopes, dates, enum handling, current unpaginated collection shapes, compatibility, and declared authentication requirements. They validate serialization and interface declarations; AUTH-001/AUTH-002, PATCH-001, and MEDIA-001 remain responsible for runtime enforcement and may not change the frozen interface without reopening M1. No unrelated UI, persistence, background-job, or product feature work belongs here.

Native macOS contract/model tests must run without requiring the full app UI. If the current app-module layout prevents that, make the smallest contract-test boundary needed inside this milestone; do not claim the repository-caused compile failure as an environmental blocker.

Before editing, add exactly one SEC-045 section to `TODO.md`. When every criterion below passes, move that exact section to `IMPLEMENTED.md`; small intermediate commits may be used, but the documentation completion commit identifies the one SEC unit.

M1 acceptance:

- formatting, Clippy with warnings denied, all Rust tests, and Release build pass;
- the supported Rust/Xcode discovery policy is explicit and reproducible;
- the iOS/macOS feature and shared-model boundary is explicit; accidental visionOS claims are removed or deliberately deferred;
- one canonical contract records route, security, PATCH, media, error, validation, pagination, version, and migration decisions without inventing product behavior;
- Rust/OpenAPI/MCP/Swift fixtures agree and deterministic local parity fails on drift;
- iOS and native-macOS model/networking tests pass unsigned on discovered destinations;
- existing-device migration/re-pair and backward-compatibility rules are explicit;
- all shared contract paths remain single-owner and all deferred runtime tasks remain open;
- no signing identity, real Keychain item, production credential/service, or real data is used.

### M2 — Establish the trust and local security boundary

Tasks: AUTH-001, AUTH-002, AUTH-003, SAFE-001.

First add a fail-closed route/tool classification and local-operator pairing boundary. Then implement proof-of-possession and a revocable session extractor used by ordinary protected JSON operations and the Apple shared transport. Migrate or require re-pairing for existing credentials according to M1. Once that shared session boundary is stable, web authentication/CSRF work and local file/diagnostic hardening may run in parallel in their non-overlapping paths.

M2 is complete only when negative tests demonstrate that anonymous, replayed, expired, closed, revoked, cross-site, and wrong-scope requests cannot mutate or read protected wardrobe state. A UI showing “connected” is not evidence.

M2 acceptance:

- public/protected/operator-only matrices are enforced for HTTP, web, and MCP as specified;
- certificate text alone cannot open a session;
- protected API calls fail without valid session context and succeed with it;
- pairing initiation and device/session inventories are no longer anonymous;
- web mutation CSRF and auth tests pass;
- sensitive file modes and diagnostic redaction pass on throwaway data;
- shared Swift/iOS transport fixtures exercise expiry/revocation; MAC-001 repeats them natively once the Mac target compiles.

### M3 — Implement frozen update and media behavior

Tasks: PATCH-001, then MEDIA-001. These run sequentially under the contract integrator because their current Rust and Swift files overlap.

Introduce a locally consistent tri-state wire representation without contaminating domain option types. Apply it to every documented update transport and field, including MCP, and expose explicit clear intent in Swift. Then replace implicit multipart behavior with the frozen size/type/count policy, bounded transfer/spooling, stable errors, cleanup, and Apple preflight/progress semantics.

M3 acceptance:

- absent/value/null matrices pass for item/trip/tag and MCP updates;
- the original curl null-clear reproduction now clears values;
- media just below, at, and above limits returns documented outcomes;
- interrupted/unsupported/multi-file paths leave no orphan row/file;
- client does not aggregate unbounded media bytes and errors are per-file/actionable;
- all contract fixtures remain green.

### M4 — Make native macOS a real supported build target

Task: MAC-001.

Create minimal platform adapters for device identity/name, clipboard, loopback rules, media picker behavior, lifecycle, and transport labels. Remove unconditional UIKit dependencies from the Mac compilation path. Correct the shared target's platform settings and least-privilege outgoing-network sandbox entitlement. Preserve iOS behavior and avoid a parallel business layer.

M4 acceptance:

- unsigned Debug and Release native Mac builds pass;
- shared and Mac-specific tests pass;
- a Mac app connects to a loopback throwaway backend with the authenticated session flow;
- built entitlements and Info.plist match the approved platform matrix;
- no iOS-only terminology remains in observable Mac behavior.

### M5 — Close server correctness, operability, and durability gaps

Tasks: DATA-001, DATA-002, DATA-003, DATA-004, WEB-001, ANALYZE-001, and BACKUP-001.

The server service/persistence owner fixes reference validation, nested ownership/row counts, and calendar dates against frozen error semantics. The media integrity owner adds transaction/compensation/reconciliation behavior after MEDIA-001. The web owner preserves actionable expected failures and redacts operator-only details. The analysis owner then adds process timeout/concurrency/cancellation, untrusted-image threat controls, and scratch cleanup. A separate backup owner may implement supported SQLite snapshot backup and export consistency concurrently only when its exact path claim stays outside repository/service files.

M5 acceptance:

- malformed/missing/foreign resources never leak generic database errors;
- wrong-parent/missing/repeated nested mutations cannot falsely succeed;
- media file/row invariants survive injected failures and restart;
- impossible item/trip dates and invalid trip ordering are rejected consistently;
- expected web failures remain actionable while internal paths and operations stay private;
- Codex analysis is protected, bounded, cancellable, environment-conscious, and leaves no scratch data after tested outcomes;
- fresh, prior-schema upgrade, active-WAL, and concurrent-backup fixtures pass integrity/content checks;
- no existing migration is edited and no real data is used.

### M6 — Complete required Apple-client behavior

Tasks: IOS-002 first, then IOS-001 and IOS-003; MAC-002 may run beside iOS-only work after shared boundaries are stable.

The Apple transport owner finishes strict URL/profile identity, per-server credential storage, cancellation, bounded retry, and stable error-code handling for both platforms. Then the iOS feature owner fixes detail/list/navigation state and media UX in iOS-only paths. The Mac owner implements the approved companion subset using Mac-specific views/adapters, without editing shared transport or Xcode project files directly.

M6 acceptance:

- rapid profile edits, multiple servers, expiry/reconnect, revoke/forget, and cancellation have deterministic tests;
- item state refresh and item-versus-media failure separation pass;
- media picker/transfer errors and progress are honest and bounded;
- every required capability in the platform matrix is reachable on iOS and Mac;
- all Apple unit/UI tests and Debug/Release builds pass.

### M7 — Release, automation, and documentation closure

Tasks: REL-001, CI-001, DOC-001.

The Apple project owner resolves deployment policy, generated Info.plist/ATS behavior, app icons, names/identifiers, entitlements, signing-neutral configuration, and privacy checklist without uploading or requesting credentials. The tooling owner enables pinned non-deploying CI/security/dependency/coverage/contract/migration gates after REL-001, ANALYZE-001, and BACKUP-001 pass. Triggering or observing a hosted run requires explicit user authorization to push or execute externally. The documentation integrator runs last and reconciles every command and product statement with the final artifacts.

M7 acceptance:

- full local gates below pass on a clean revision;
- a hosted CI run passes on the supported runners;
- built Info.plists, entitlements, icons, and unsigned Release products match policy;
- docs contain no placeholder path, machine-local link, stale anonymous-trust claim, or undocumented required feature;
- every P0/P1 task is DONE with evidence and each completion commit has one SEC section;
- no deployment, notarization, production access, or credential change occurred.

### Deferred decision gate

The explicitly deferred P2 tasks are DEP-001, DISC-001, SCAN-001, PARITY-001, CACHE-001, MEDIAUX-001, BACKUP-002, HARDEN-001, A11Y-001, CONF-001, and CLEAN-001. They remain outside completion. Their exact command profiles and parallelization constraints stay recorded in the per-task rows and deferred cards in `TASKS.md`. After M7, the product owner may promote one task at a time. Promotion requires priority, paths, dependencies, contract effects, exact verification commands, and a living plan; it must not reopen completed interfaces incidentally.

## Progress

- [x] 2026-07-15 — Read repository tracking, architecture, docs, contracts, Swift target, history, and build configuration.
- [x] 2026-07-15 — Completed independent server, iOS, macOS, shared-contract, and build/release investigations.
- [x] 2026-07-15 — Ran the safe baseline checks and reproduced Clippy, PATCH, upload-size, Apple-test, and native-Mac failures.
- [x] 2026-07-15 — Classified security blockers, required gaps, correctness defects, tooling gaps, and optional work in `PROJECT_AUDIT.md` and `TASKS.md`.
- [x] Complete final audit-document consistency review and mark AUD-001 DONE.
- [ ] Begin `SEC-045 — Stabilize shared API contracts` only after the AUD-001 checkpoint commit exists and all shared paths are claimed by one owner.

No production implementation task has started.

## Surprises and discoveries

- The repository has a real, tested Rust application and a broad iOS client despite an empty `TODO.md`; tracking emptiness was not completion evidence.
- The only Apple target already advertises native macOS, but repository documentation mentions only iOS and the target does not compile on Mac.
- Pairing/session tables and UI are implemented, but normal data operations do not consume them. This is a control-flow security gap, not just missing documentation.
- An idle/concurrent-server backup probe produced a valid one-item database and no WAL file. Backup corruption was therefore not reproduced; the unresolved issue is snapshot guarantees under a forced concurrent write.
- Project settings contain an ATS local-network key, while the audited built Info.plist did not. Release acceptance must inspect the built product rather than trusting project text.
- The app target supports visionOS in settings, but no visionOS runtime is installed and no product requirement mentions it. It is not a claimed platform in this plan.
- Interactive browser QA was blocked because the in-app browser controller was unavailable; curl proved HTTP behavior but not DOM/forms/accessibility.

## Decision log

### 2026-07-15 — PLAN-D01: API/security before client feature parallelism

Stabilize the v1 interface, executable fixtures, and authenticated-session behavior before dependent iOS/macOS work splits. Alternative rejected: fix visible client screens first and adapt later; it would encode the current insecure/drifting interface twice.

### 2026-07-15 — PLAN-D02: Existing target is the Mac starting point

Treat the existing native-macOS-declared SwiftUI target as the intended Mac client, while limiting required capability to the PLAT-001 matrix. Alternative rejected for now: invent a separate AppKit target or full web-parity product without evidence.

### 2026-07-15 — PLAN-D03: Proof/session outcome, not mandated transport technology

Require credential possession, server authenticity, confidentiality within the accepted LAN threat model, replay resistance, expiry, revocation, and protected requests, but let M1 select the smallest compatible design. Full mTLS and on-device key generation remain alternatives because current docs call them future refinements. If M1 cannot protect hostile-LAN enrollment/session traffic compatibly, keep the supported interim loopback-only and document the residual risk.

### 2026-07-15 — PLAN-D04: Single owner for shared contracts and Xcode metadata

Do not allow parallel edits to the central Rust API/service files, OpenAPI, Swift transport/models, or Xcode project. Parallel speed is recovered after platform and contract boundaries exist.

### 2026-07-15 — PLAN-D05: Conservative backup scope

Require a snapshot-consistent SQLite backup and honest export boundary, while preserving the documented separate media-tree backup. A new restore/archive product remains P2.

### 2026-07-15 — PLAN-D06: First implementation unit is contract stabilization

Use SEC-045 for BASE-001, BASE-002, PLAT-001, CON-001, TEST-APPLE-001, and CON-002 as one bounded shared-contract milestone. The three mechanical Clippy corrections are its explicit gate prerequisite and the only non-contract source edits allowed. Runtime authorization, PATCH behavior, media implementation, persistence, and UI remain later tasks.

## Exact commands

Run commands from the repository root. Update the living plan if discovery shows a different supported destination; never substitute a guessed name.

### Preflight and ownership

```bash
git status --short --branch
rg -n '^## SEC-' TODO.md IMPLEMENTED.md
cargo metadata --no-deps --format-version 1
xcodebuild -workspace ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace -list -json
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -list -json
xcrun simctl list devices available
xcodebuild -workspace ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace -scheme MyWardrobeHelperiOS -showdestinations
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -showdestinations
```

Expected: clean or understood path-scoped worktree; last completed section SEC-044 before SEC-045 begins; commands exit 0. The Xcode destination warning is recorded until fixed rather than ignored.

### Required Rust gates

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --all-features
cargo build --locked --release --all-features
cargo run --locked -- help
```

Expected at completion: all exit 0. At the audit baseline only Clippy exits 101.

### Fresh data, migration, backup, and export smoke

```bash
(
  set -euo pipefail
  audit_root="$(mktemp -d /tmp/mywardrobehelper-plan.XXXXXX)"
  trap 'rm -rf "$audit_root"' EXIT
  cargo run --locked -- --data-dir "$audit_root/data" init
  cargo run --locked -- --data-dir "$audit_root/data" doctor
  expected_migrations="$(find migrations -maxdepth 1 -name '*.sql' | wc -l | tr -d ' ')"
  applied_migrations="$(sqlite3 "$audit_root/data/wardrobe.sqlite3" 'SELECT COUNT(*) FROM _sqlx_migrations WHERE success = 1;')"
  test "$applied_migrations" = "$expected_migrations"
  test "$(sqlite3 "$audit_root/data/wardrobe.sqlite3" 'PRAGMA integrity_check;')" = 'ok'
  test -z "$(sqlite3 "$audit_root/data/wardrobe.sqlite3" 'PRAGMA foreign_key_check;')"
  cargo run --locked -- --data-dir "$audit_root/data" backup
  backup_file="$(find "$audit_root/data/backups" -type f -name '*.sqlite3' -print -quit)"
  test -n "$backup_file"
  test "$(sqlite3 "$backup_file" 'PRAGMA integrity_check;')" = 'ok'
  cargo run --locked -- --data-dir "$audit_root/data" export
  cargo run --locked -- --data-dir "$audit_root/data" logs recent
)
```

Expected: all exit 0, three or later expected migrations, no real `.data` access, backup still explicitly reports whether media is included. A migration milestone also restores a committed immediately-previous-schema fixture into a new throwaway copy, upgrades it, asserts rows/schema, and runs doctor; its task plan records the exact fixture path once created.

### Loopback HTTP and combined MCP smoke

```bash
(
  set -euo pipefail
  runtime_root="$(mktemp -d /tmp/mywardrobehelper-runtime.XXXXXX)"
  runtime_pid=''
  cleanup_runtime() {
    if [ -n "$runtime_pid" ]; then
      kill "$runtime_pid" 2>/dev/null || true
      wait "$runtime_pid" 2>/dev/null || true
    fi
    rm -rf "$runtime_root"
  }
  trap cleanup_runtime EXIT INT TERM
  ./target/release/mywardrobehelper --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18787 run >"$runtime_root/run.log" 2>&1 &
  runtime_pid=$!
  runtime_ready=1
  for attempt in 1 2 3 4 5 6 7 8 9 10; do
    if curl --fail --silent http://127.0.0.1:18787/api/v1/health | jq -e '.status == "ok"' >/dev/null; then
      runtime_ready=0
      break
    fi
    sleep 1
  done
  test "$runtime_ready" -eq 0
  curl --fail --silent http://127.0.0.1:18787/ >/dev/null
  curl --fail --silent http://127.0.0.1:18787/api/v1/server-info >/dev/null
  ./target/release/mywardrobehelper --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18787 mcp connect </dev/null
)
```

Expected: health exits 0; server starts only on loopback. `mcp connect </dev/null` validates bridge connection and exits after EOF. Milestones that change MCP schemas additionally run their committed JSON-RPC fixture harness, whose exact path is added by CON-002.

### Contract syntax and tracked-risk scans

```bash
jq empty openapi/openapi.json
rg -n 'TODO|FIXME|HACK|XXX|fatalError\(|preconditionFailure\(|XCTSkip|#if false|ignore' src tests ios openapi docs
git ls-files | rg '(^|/)(\.env|.*\.pem|.*\.key|.*\.p12|.*\.mobileprovision)$'
git grep -l -E '(BEGIN (RSA |EC |OPENSSH )?PRIVATE KEY|AKIA[0-9A-Z]{16}|gh[pousr]_[A-Za-z0-9_]{20,})' -- . ':(exclude)PROJECT_AUDIT.md' ':(exclude)TASKS.md'
```

Expected: OpenAPI exits 0; every flagged placeholder/disabled check is classified; the tracked sensitive-file name scan exits 1 when empty; the content scan prints filenames only and every match is reviewed without exposing values. CI-001 adds a pinned history-aware scanner rather than treating either scan as sufficient.

### Xcode project and Swift fallback validation

```bash
plutil -lint ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj
xmllint --noout ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace/contents.xcworkspacedata
sdk_path="$(xcrun --sdk iphonesimulator --show-sdk-path)"
sdk_version="$(xcrun --sdk iphonesimulator --show-sdk-version)"
find ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS -name '*.swift' -print0 | xargs -0 xcrun swiftc -typecheck -sdk "$sdk_path" -target "arm64-apple-ios${sdk_version}-simulator"
```

Expected on the audited toolchain: all exit 0. Update the target triple only after discovery and support-policy changes are committed.

### Unsigned Apple builds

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

Expected at final completion: all exit 0. At baseline the iOS commands pass and the macOS commands exit 65 on UIKit imports.

### Apple contract/model tests after TEST-APPLE-001

```bash
(
  set -euo pipefail
  ios_tests="$(mktemp -d /tmp/mywardrobehelper-ios-tests.XXXXXX)"
  mac_tests="$(mktemp -d /tmp/mywardrobehelper-macos-tests.XXXXXX)"
  trap 'rm -rf "$ios_tests" "$mac_tests"' EXIT
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=iOS Simulator,name=iPhone 17 Pro,OS=26.5' -derivedDataPath "$ios_tests" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO test
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=macOS,arch=arm64' -derivedDataPath "$mac_tests" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO test
)
```

Expected after TEST-APPLE-001 inside SEC-045: both contract/model commands exit 0 without requiring unrelated UI behavior. MAC-001 later makes the complete native app build and its platform-adapter tests pass. At baseline both test commands exit 66 because the scheme has no test action, and the ordinary Mac app build separately exits 65. Before a future run, rediscover destinations and update this living plan if iPhone 17 Pro / iOS 26.5 is no longer installed.

### Final diff and SEC packaging

```bash
git diff --check
git status --short
git diff --stat
git diff --name-only
git add -- TODO.md IMPLEMENTED.md
git diff --cached --name-only
git diff --cached --check
```

The final two staging commands are illustrative only for the tracking files; the milestone owner adds the exact implementation paths explicitly in the active plan. Never use `git add -A` for completion packaging.

## Acceptance criteria and verification evidence

Repository completion requires all of the following on the same final revision:

- Every P0 and P1 entry in `TASKS.md` is `DONE`; all P2 entries remain clearly deferred or have separately accepted plans.
- Required Rust format, Clippy, tests, Release build, CLI, migrations, loopback HTTP, MCP, backup/export, contract, and security gates pass.
- API/web/MCP authorization negative tests prove anonymous/replayed/expired/revoked/cross-site access cannot reach protected behavior.
- Rust/OpenAPI/MCP/Swift fixtures agree, including explicit null, rich suggestions, errors, sessions, and media limits.
- iOS and native macOS Debug/Release unsigned builds and configured tests pass on discovered destinations.
- Built Apple artifacts have correct Info.plist keys, entitlements, assets, identity policy, and no embedded credential.
- CI runs the same supported gates without deployment.
- README/docs/AGENTS/plans/tasks match observable behavior and contain reproducible commands.
- Migration and filesystem failure tests use throwaway fixtures and prove recovery; no real data is touched.
- Each completion commit contains exactly one SEC section and a path-scoped reviewed diff.

Evidence format follows `PLANS.md`, for example:

```text
2026-07-15 13:22 CEST | exit 65 | xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'generic/platform=macOS' -derivedDataPath /tmp/mwh-audit-macos-debug CODE_SIGNING_ALLOWED=NO build | UIKit unavailable in ConnectionViewModel.swift and CreateItemView.swift
```

The milestone owner appends actual evidence after execution. This plan does not pre-mark expected future commands as passing.

## Rollback and recovery

General rollback is path-scoped and commit-scoped. Preserve unrelated changes; use a normal revert of the single SEC completion commit or an explicit inverse patch. Never use `git reset --hard`, delete `.data`, overwrite Keychain contents, or edit an already-shipped migration.

- M0 audit documentation: revert only the documentation checkpoint commit. M1 contract/tooling: revert the SEC-045 commits as a unit before downstream branches start; DerivedData and throwaway roots under `/tmp` may be removed after the owning process exits.
- Contract/security: retain backward parsing only when M1 requires it. If proof/session migration cannot complete safely, stop before activating enforcement and leave old data intact; require documented re-pair rather than silently weakening checks.
- Database: add forward-only numbered migrations. Test from immediately prior fixtures before any user-facing instruction. If a migration fails on throwaway data, fix forward or revert the unshipped task commit; never run a destructive down migration against user data.
- Permissions: diagnose before changing existing modes. A repair action must preserve owner/content and report each path; rollback restores only recorded previous modes, never deletes keys.
- Media: stage new files in a controlled temporary location and make finalization/reconciliation idempotent. On failure, preserve the original file/row and emit a recovery record according to the task plan.
- Apple credentials: migrate by copying/validating into a server-scoped Keychain record before removing legacy state. If validation fails, keep the legacy record and ask the operator to re-pair; never print it.
- Apple project/settings: keep signing disabled in validation. Revert the task commit if project syntax, iOS behavior, or required platform builds regress.
- CI/release: workflows remain non-deploying. Revert a failing policy change rather than bypassing a required gate without a recorded decision.

## Stopping rules

Stop the active milestone and report the exact blocker when:

- a route, error, PATCH, media, pairing, credential, or version behavior is not resolved by CON-001;
- implementation would require mTLS, on-device key generation, a second Apple target, full parity, or another P2 scope without approval;
- a new dependency, public contract break, migration, entitlement, minimum-OS change, or many-file refactor is needed outside the active task;
- another worktree owns a shared contract, service, migration, Swift transport, Xcode project, or tracking path;
- a migration/permission/media operation might alter real data, credentials, ownership, or the operator's signing setup;
- verification would require production services, deployment, notarization, paid credentials, or destructive cleanup;
- a previously green unrelated required gate becomes red and cannot be explained by the active diff;
- fixtures reveal Rust/OpenAPI/MCP/Swift disagreement after dependent client work has begun;
- a browser-only acceptance criterion remains unverified because the browser controller is unavailable;
- the working tree contains overlapping user changes that cannot be preserved safely.

Do not mark a task complete because the change seems correct, a subset passes, or a blocker is environmental. Keep it `BLOCKED` with evidence.

## Outcomes and retrospective

Current outcome: the repository has an evidence-based completion architecture and ordered task graph, but no production completion milestone has been implemented. AUD-001 is complete once the Prompt 1 documentation checkpoint commit exists on `completion/integration`. `SEC-045 — Stabilize shared API contracts` is then the only authorized first implementation unit.

At final product completion, replace this section with delivered behavior, deviations from decisions, final command evidence, remaining P2 work, and links to the matching SEC commits.
