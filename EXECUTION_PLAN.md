# Repository completion execution plan

- Status: `COMPLETE`
- Tasks: all non-deferred tasks in `TASKS.md`
- Owner: completion coordinator; milestone owners are assigned below
- Branch/worktree: integration on `completion/integration`; later component worktrees branch only where this plan permits
- Created: 2026-07-15
- Last updated: 2026-12-07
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

The Apple source is one SwiftUI target under `ios/MyWardrobeHelperiOS/`. At the July audit it built for iOS and failed for native macOS. The shared target now builds and passes tests on both platforms. It consumes the JSON API through Swift Codable models and `APIClient`; it must not acquire independent business rules or authoritative persistence.

The July baseline in `PROJECT_AUDIT.md` recorded the following failures:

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
        +----------------------+----------------------+----------------------+
        |                      |                      |                      |
        v                      v                      v                      v
M2 server                M2 iOS                M2 macOS              M2 quality
AUTH-001 -> AUTH-002      IOS-002                MAC-001               QA-001
              |
      +-------+-------+
      |               |
      v               v
 AUTH-003          SAFE-001
      +-------+-------+
              |
              v
M3 PATCH-001 -> MEDIA-001
              |
      +-------+-------------------------+-------------------------+
      |                                 |                         |
      v                                 v                         v
M4 server                        M5 Apple features           M4 quality
DATA-001 -> DATA-002          IOS-001  IOS-003  MAC-002      BACKUP-001
              |                    \      |      /                 |
              v                     \     |     /                  |
          DATA-003                   M6 REL-001                     |
              |                         |                          |
              v                         |                          |
          DATA-004                     |                          |
              |                         |                          |
              v                         |                          |
           WEB-001                      |                          |
              |                         |                          |
              v                         |                          |
         ANALYZE-001                    |                          |
              +-------------------------+--------------------------+
                                        |
                                        v
                                M7 CI-001 -> DOC-001
```

M2 is the Prompt-3 handoff immediately after M1: all four worktrees start from the same committed CON-002 revision and edit only the paths below. Runtime feature work that depends on authorization or media still waits for AUTH-002 and MEDIA-001; a frozen contract is not mistaken for implemented security.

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

Shared-path handoff is sequential. The M1 contract owner exclusively owns OpenAPI, Rust/MCP wire declarations, fixtures, `Models/APIModels.swift`, `Networking/APIClient.swift`, and Apple test metadata until SEC-045 integrates. In M2 the server security owner edits no Apple source; the iOS worktree exclusively receives `Networking/APIClient.swift` plus Keychain/profile/session services; the macOS worktree exclusively receives `ConnectionViewModel.swift`, `CreateItemView.swift`, and new platform adapters. Models/schemas stay frozen and coordinator-owned, and the Xcode project remains coordinator-owned. M2 integrates before M3 receives update/media runtime paths. Any model/schema change stops all worktrees and reopens M1.

### Safe worktrees

- M0 is documentation-only on `completion/integration`.
- M1 is single-owner. Contract, fixture, shared Swift, and Xcode test-target paths must not be split across worktrees.
- M2 is explicitly worktree-safe immediately after M1 under the branch/path table below. Within the server branch, `SAFE-001` filesystem-mode work confined to `src/app/` and `src/infra/` may run beside web-template CSRF work after AUTH-002, but API redaction remains a sequential server-owner substep.
- M3 PATCH and media touch the same large API/service/Swift transport files. Execute them sequentially against the frozen M1 interface.
- M4 and M5 may start from the same post-M3 integration commit because Apple feature paths and the server correctness chain are disjoint. BACKUP-001 may also branch only if confined to `src/app/` and a new disjoint helper.
- M4 DATA-001 through DATA-004, WEB-001, and ANALYZE-001 run sequentially because service/repository/API/web paths can overlap. If BACKUP-001 needs repository/service files, serialize it with that chain.
- M5 iOS item/media files and isolated macOS-only UI may run separately only after their listed M2/M3 dependencies. The coordinator alone edits frozen models, shared app navigation, schemes, entitlements, and `project.pbxproj`.
- M6 REL-001 begins after every required Apple feature task. M7 CI-001 runs only after QA-001, REL-001, server analysis, and backup integrate; DOC-001 runs last.

Prospective Prompt-3 mapping (actual sibling paths are recorded before creation and never guessed):

| Branch | First eligible tasks after M1 | Exclusive worktree paths | Central/request-only paths |
|---|---|---|---|
| `completion/server` | AUTH-001, then AUTH-002; AUTH-003/SAFE-001 after their dependency | server auth/service/repository/API/web/infra paths named by those tasks | schemas/models, lockfile, migrations ordering, ledgers |
| `completion/ios` | IOS-002 | `Networking/APIClient.swift`, Keychain/profile/session services, iOS-owned tests | `Models/APIModels.swift`, MAC-001 view files, `project.pbxproj`, ledgers |
| `completion/macos` | MAC-001 | `ConnectionViewModel.swift`, `CreateItemView.swift`, new platform adapters and Mac tests | API client/models, `project.pbxproj`, schemes/entitlements, ledgers |
| `completion/quality` | QA-001 | new local verification script and its focused validation/docs only | CI workflows, root config, lockfile, contracts, production source, ledgers |

Every worktree begins from the same milestone integration commit and records its exact base. If a frozen contract changes, dependent worktrees stop and rebase only after the contract owner updates fixtures and the decision log.

Current browser acceptance checks use 127.0.0.1:18792 with temporary data and a fresh browser profile; 18787–18789 are reserved for the Swift-to-Rust HTTPS integration.

The four M2 worktrees start at SEC-045 commit `f56db37`. Their physical roots are /private/tmp/mywardrobehelper-08b056f-m2/server, /private/tmp/mywardrobehelper-08b056f-m2/ios, /private/tmp/mywardrobehelper-08b056f-m2/macos and /private/tmp/mywardrobehelper-08b056f-m2/quality. The coordinator owns integration and project membership for each new test source. SEC-046 maps to AUTH-001, SEC-047 to AUTH-002, SEC-048 to AUTH-003, SEC-049 to SAFE-001, SEC-050 to IOS-002, SEC-051 to MAC-001 and SEC-052 to QA-001. Each accepted task is integrated as a separate unit; later server tasks begin when their dependencies pass.

The M3 contract owner will use `completion/updates` at /private/tmp/mywardrobehelper-08b056f-m3, starting at the completed M2 integration commit. SEC-053 covers PATCH-001, followed by SEC-054 for MEDIA-001. The server correctness chain uses SEC-055 through SEC-060 for DATA-001, DATA-002, DATA-003, DATA-004, WEB-001 and ANALYZE-001 in that order. SEC-061 covers BACKUP-001. The client tasks IOS-001, IOS-003 and MAC-002 use SEC-062, SEC-063 and SEC-064. SEC-065, SEC-066 and SEC-067 cover REL-001, CI-001 and DOC-001. Each owner records its actual base and acceptance evidence at the time of execution.

After M3 integrates, the coordinator will record its commit and create sibling worktrees under /private/tmp/mywardrobehelper-08b056f-m4. Branch `completion/correctness` at `server` owns the sequential server chain. Branch `completion/snapshots` at `backup` owns only the backup CLI, snapshot/export code under src/app, its independent fixtures and operator documentation. Branch `completion/item-client` at `ios` owns the shared item client and simulator tests. Branch `completion/mac-client` at `macos` owns Mac window commands, Mac-specific features and tests. The coordinator owns shared app composition, project membership, schemes and ledgers. Shared Apple harness and navigation edits integrate with IOS-001 before their use in Mac acceptance. Each branch starts from the same M3 revision and takes its dependencies through integration.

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

### M2 — Execute the post-contract parallel foundations

Tasks by Prompt-3 worktree: server owns AUTH-001, AUTH-002, AUTH-003, and SAFE-001; iOS owns IOS-002; macOS owns MAC-001; quality owns QA-001.

All four branches start from the committed M1 revision. The server first adds a fail-closed route/tool classification and local-operator pairing boundary, then proof-of-possession and revocable session enforcement. Once AUTH-002 is stable, web CSRF work and disjoint local file/diagnostic hardening may proceed. In parallel, iOS implements the frozen profile/credential/session transport, macOS removes shared-view platform assumptions and establishes the native build, and quality adds only the fail-fast local gate runner. Shared schemas/models, project metadata, and ledgers remain central.

M2 is complete only after all four branches are integrated and their cross-branch fixtures rerun. Negative tests must demonstrate that anonymous, replayed, expired, closed, revoked, cross-site, and wrong-scope requests cannot mutate or read protected wardrobe state. A UI showing “connected” is not evidence.

M2 acceptance:

- public/protected/operator-only matrices are enforced for HTTP, web, and MCP as specified;
- certificate text alone cannot open a session;
- protected API calls fail without valid session context and succeed with it;
- pairing initiation and device/session inventories are no longer anonymous;
- web mutation CSRF and auth tests pass;
- sensitive file modes and diagnostic redaction pass on throwaway data;
- iOS transport fixtures exercise URL/profile isolation, expiry/revocation, retry, and cancellation against the frozen contract;
- unsigned native Mac Debug/Release builds and platform-adapter tests pass without regressing iOS;
- the local quality harness propagates failures, cleans temporary state, and reruns all frozen M1 gates.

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

### M4 — Close server correctness, operability, and durability gaps

Tasks: DATA-001, DATA-002, DATA-003, DATA-004, WEB-001, ANALYZE-001, and BACKUP-001.

The server service/persistence owner fixes reference validation, nested ownership/row counts, and calendar dates against frozen error semantics. The media integrity owner adds transaction/compensation/reconciliation behavior after MEDIA-001. The web owner preserves actionable expected failures and redacts operator-only details. The analysis owner then adds process timeout/concurrency/cancellation, untrusted-image threat controls, and scratch cleanup. A separate backup owner may implement supported SQLite snapshot backup and export consistency concurrently only when its exact path claim stays outside repository/service files.

M4 acceptance:

- malformed/missing/foreign resources never leak generic database errors;
- wrong-parent/missing/repeated nested mutations cannot falsely succeed;
- media file/row invariants survive injected failures and restart;
- impossible item/trip dates and invalid trip ordering are rejected consistently;
- expected web failures remain actionable while internal paths and operations stay private;
- Codex analysis is protected, bounded, cancellable, environment-conscious, and leaves no scratch data after tested outcomes;
- fresh, prior-schema upgrade, active-WAL, and concurrent-backup fixtures pass integrity/content checks;
- no existing migration is edited and no real data is used.

### M5 — Complete required Apple-client behavior

Tasks: IOS-001, IOS-003, and MAC-002 after their M2/M3 dependencies.

The iOS feature owner fixes detail/list/navigation state and media UX in iOS-only paths. The Mac owner implements the approved companion subset and authenticated loopback integration using Mac-specific views/adapters, without editing frozen transport/models or Xcode project files directly.

M5 acceptance:

- item state refresh and item-versus-media failure separation pass;
- media picker/transfer errors and progress are honest and bounded;
- authenticated throwaway-loopback behavior passes on both Apple platforms;
- every required capability in the platform matrix is reachable on iOS and Mac;
- all Apple unit/UI tests and Debug/Release builds pass.

### M6 — Establish Apple release readiness without deploying

Task: REL-001.

The Apple project owner resolves deployment policy, generated Info.plist/ATS behavior, app icons, names/identifiers, entitlements, signing-neutral configuration, and privacy checklist without uploading or requesting credentials.

M6 acceptance:

- built Info.plists, entitlements, icons, and unsigned Release products match the approved policy;
- support/deployment destinations and privacy/signing boundaries are documented and verified;
- no deployment, notarization, production access, upload, or credential change occurred.

### M7 — Automation and documentation closure

Tasks: CI-001, DOC-001.

The tooling owner enables pinned non-deploying CI/security/dependency/coverage/contract/migration gates after QA-001, REL-001, ANALYZE-001, and BACKUP-001 pass. Triggering or observing a hosted run requires explicit user authorization to push or execute externally. The documentation integrator runs last and reconciles every command and product statement with the final artifacts.

M7 acceptance:

- full local gates below pass on a clean revision;
- a hosted CI run passes on the supported runners;
- docs contain no placeholder path, machine-local link, stale anonymous-trust claim, or undocumented required feature;
- every P0/P1 task is DONE with evidence and each completion commit has one SEC section;
- no deployment, notarization, production access, or credential change occurred.

### Deferred decision gate

The explicitly deferred P2 tasks are DEP-001, DISC-001, SCAN-001, PARITY-001, CACHE-001, MEDIAUX-001, BACKUP-002, HARDEN-001, A11Y-001, CONF-001, and CLEAN-001. They remain outside completion. Their exact command profiles and parallelization constraints stay recorded in the per-task rows and deferred cards in `TASKS.md`. After M7, the product owner may promote one task at a time. Promotion requires priority, paths, dependencies, contract effects, exact verification commands, and a living plan; it must not reopen completed interfaces incidentally.

## Progress

Dated entries record the state at that time. The task index and completion entries record the final disposition.

- [x] 2026-07-15 — Read repository tracking, architecture, docs, contracts, Swift target, history, and build configuration.
- [x] 2026-07-15 — Completed independent server, iOS, macOS, shared-contract, and build/release investigations.
- [x] 2026-07-15 — Ran the safe baseline checks and reproduced Clippy, PATCH, upload-size, Apple-test, and native-Mac failures.
- [x] 2026-07-15 — Classified security blockers, required gaps, correctness defects, tooling gaps, and optional work in `PROJECT_AUDIT.md` and `TASKS.md`.
- [x] Complete final audit-document consistency review and mark AUD-001 DONE.
- [x] 2026-12-06 16:14 CET — Started SEC-045 on `completion/integration` at audit checkpoint `08b056f`. The completion coordinator holds the M1 contract, Apple project and tracking paths in the single integration worktree. The five existing audit-document edits predate this work.
- [x] 2026-12-06 16:20 CET — BASE-001 passed V-RUST and V-DOC-DIFF. The user approved coordinated P0/P1 changes across backend, contract and Apple paths, including documented client migration.
- [x] 2026-12-06 16:22 CET — BASE-002 passed using the pinned compiler. Verified both iOS configurations and the backend CLI, HTTP and MCP entry points.
- [x] 2026-12-06 16:24 CET — PLAT-001 recorded the Apple support matrix and removed visionOS. macOS application validation remains with MAC-001.
- [x] 2026-12-06 16:30 CET — CON-001 completed the v1 decision record. The user chose in-process TLS and approved the required dependencies.
- [x] 2026-12-06 16:35 CET — TEST-APPLE-001 added a shared hostless test bundle to the existing scheme. All three tests passed on iOS and macOS.
- [x] 2026-12-06 16:55 CET — CON-002 synchronized OpenAPI, MCP, Rust and Swift and added executable fixture parity. SEC-045 is the common base for the four M2 worktrees. Their exclusive roots will be /private/tmp/mywardrobehelper-08b056f-m2/{server,ios,macos,quality}.
- [ ] Complete CON-002 and commit SEC-045 before the M2 handoff.
- [x] 2026-12-06 17:03 CET — QA-001 passed V-QUALITY on component commit `a026782`. The two `bash -n` script checks, `scripts/test_verify_local.sh` and `CARGO_TARGET_DIR=/Users/andreabozzato/PycharmProjects/MyWardrobeHelper/target scripts/verify_local.sh` exited 0 with 92 Rust tests and seven XCTest cases per platform. Synthetic early and late failures preserved diagnostics and exit codes 29 and 73. The temporary simulator and data tree were removed. Revert SEC-052 to remove the standalone runner.
- [x] 2026-12-06 17:05 CET — MAC-001 at component commit `280284d`, plus coordinator-owned platform test membership, passed all four “Unsigned Apple builds” commands on integration and both V-CONTRACT XCTest actions (10 macOS, 9 iOS). V-RUST, Xcode project lint and diff validation exited 0. Roll back SEC-051 to remove the adapters and restore the previous iOS-only build baseline.
- [x] 2026-12-06 17:14 CET — IOS-002 integrated transport checkpoint `cabe169` and shared UI bindings `1df1334`, `f9a289c`. Both V-CONTRACT test actions (18 native macOS, 17 iOS), all four V-APPLE-BUILD commands, plist lint, V-RUST and diff checks exited 0 on integration. Tests cover credential scoping, readback on migration, session proof, expiry/revocation, no mutation retry and cancellation. A real pinned URLSession over loopback accepted the expected CA and blocked a wrong pin before HTTP. The Mac sandbox allows outgoing client connections so the app can reach its backend; REL-001 inspects the final entitlements. Revert SEC-050 with its client fixtures, leaving credentials on the device intact.
- [x] 2026-12-06 17:15 CET — AUTH-001 at component `8390903` integrated owner-only browser approvals, 12-character codes with transactional enrollment, bounded failures and authenticated local MCP. V-RUST (105 unit, four contract and three migrations tests), V-CONTRACT fixtures, CLI help, OpenAPI syntax, project lint and diff validation exited 0. Real throwaway server at 127.0.0.1:18787 returned public health 200, anonymous items 401, and allowed synthetic operator login and enrollment-code issuance. Its loopback MCP bridge completed initialization, listing and health. See the V-SECURITY-REPRO task profile for hardened-boundary checks. Revert SEC-046 before new enrollment if rollback is needed. A v3 database snapshot restores legacy approval state; running an older insecure server against live records is unsupported.
- [x] 2026-12-06 17:25 CET — AUTH-002 at component `5f472a7` passed V-RUST (114 unit, four contract, four integration), assurance of both Swift test destinations (18 and 17 cases), schema and diff checks. The disposable CLI plus actual Swift URLSession/CryptoKit smoke on ports 18787–18789 passed fingerprint, enrollment, proof, heartbeat, item create/list/detail, close, credential removal and SQLite integrity. A strict OpenSSL client and native Apple Security accepted the fresh CA and the correct name. A disposable Chrome 158 profile also completed SEC-046 operator login, item creation, reload and list checks on port 18792. The new ring-backed axum-server TLS dependency is locked. To roll back a security upgrade, stop the server, keep the current data intact and restore a matching pre-upgrade database/CA snapshot to a separate path.
- [ ] The web and filesystem hardening owners will work separately after SEC-047. The existing server worktree owns AUTH-003. The isolated `completion/server-storage` worktree at /private/tmp/mywardrobehelper-08b056f-m2/storage owns SAFE-001 and starts from the SEC-047 integration commit.
- [x] 2026-12-06 17:33 CET — AUTH-003 at component `5045bfa` passed format, locked Clippy/test/Release on integration, 121 unit plus eight integration checks. `cargo test --locked --all-features --lib web::` passed 20. Chrome 158 at loopback port 18792 submitted the signed-in HTML form, verified JavaScript-imported fields, checked the item after reload and displayed the PNG caption after a multipart upload. Revert SEC-048 only on an isolated local checkout to reproduce the earlier behavior.
- [x] 2026-12-06 17:40 CET — Integrated SAFE-001. `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features --quiet` (143 tests), `cargo build --locked --release --all-features`, `cargo run --locked --quiet -- help`, `jq empty openapi/openapi.json` and `git diff --check` all exited 0. Disposable CLI checks exercised `init`, `doctor`, `doctor --fix-permissions`, `backup`, `export` and the documented offline CA repair/rollback. Plain doctor reported exit 1 for deliberately unsafe log permissions; the repair and final doctor exited 0.
- [x] 2026-12-06 17:41 CET — SEC-053 PATCH-001 started from completed M2 at 2f73484. The shared update worktree owns src/services and src/repositories (atomic merge), src/api and src/mcp (transport delegation), independent REST/MCP regressions in tests, and Apple item form tests. The coordinator owns contract files, docs, Xcode project and ledger. Reverting this SEC restores prior update behavior without changing stored data.
- [x] 2026-12-06 17:48 CET — Integrated PATCH-001 from fea7be3. `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features --quiet` (151), `cargo build --locked --release --all-features`, `cargo run --locked --quiet -- help`, `jq empty openapi/openapi.json` and `git diff --check` exited 0. The unsigned V-APPLE-BUILD commands and both V-CONTRACT test runs exited 0 (22 macOS, 21 iOS). On throwaway loopback, Chrome saved edits with comma-containing lists, curl cleared optional fields over authenticated HTTPS and MCP STDIO exercised the same updates against SQLite.
- [x] 2026-12-06 17:48 CET — SEC-054 MEDIA-001 starts from fb7d9c0 in the M3 worktree. Storage owns src/infra/media_storage*, the service owner owns src/services and src/repositories, and the HTTP owner owns src/api/media*, src/api/mod.rs and src/web/mod.rs. The analysis owner handles src/infra/codex_item_analyzer.rs and the MCP analysis path. The coordinator owns Cargo, src/error.rs, contracts and docs. Apple media transport follows server contract verification. Rollback reverts this SEC and preserves existing stored media and metadata.
- [x] 2026-12-06 17:57 CET — MEDIA-001 server verification passed. `cargo test --locked --all-features --test media_transports --test patch_transports` passed seven cases covering real chunked loopback, inclusive 20/128/256/257 MiB bounds, cancelled stages, analysis overhead and byte ranges. With a temporary Release server, Chrome displayed the uploaded PNG and sought an MP4. A 64 MiB streamed upload returned 201, a byte range returned 206 and a full download matched its SHA-256. Sampled resident memory rose by 880 KiB during this upload. Apple verification remains in progress.
- [x] 2026-12-06 18:06 CET — Integrated the complete M3 media behavior from e5289de. `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features --quiet` (173), `cargo build --locked --release --all-features`, `cargo run --locked --quiet -- help`, `jq empty openapi/openapi.json`, `git diff --check`, and the documented disposable CLI init/doctor/backup/export exited 0. The unsigned V-APPLE-BUILD and V-CONTRACT commands passed on all claimed destinations (34 macOS and 32 iOS tests). The real Swift client sent PNG and MP4 together to the pinned Rust loopback server and read the complete files and a selected video byte range.
- [x] 2026-12-06 18:07 CET — SEC-055 The server worktree completion/correctness at /private/tmp/mywardrobehelper-08b056f-m4/server owns service and SQL reference checks, API/MCP adapters, and focused transport/race tests. It starts at the completed M3 commit 921f701. Revert this unit to restore existing validations without a database migration.
- [x] 2026-12-06 18:07 CET — SEC-061 The backup worktree completion/snapshots at /private/tmp/mywardrobehelper-08b056f-m4/backup starts at 921f701. It owns src/app snapshot/export code and its tests, src/cli.rs command text and docs/BACKUP.md. The coordinator links the guide in README. Revert the SEC to restore the prior commands; existing backups remain readable.
- [x] 2026-12-06 18:07 CET — SEC-062 The iOS worktree completion/item-client at /private/tmp/mywardrobehelper-08b056f-m4/ios starts at 921f701. It owns shared item views/view models and test fixtures. The coordinator owns app composition and Xcode project/scheme. Roll back the unit to restore prior client behavior; backend data is unaffected.
- [x] 2026-12-06 18:07 CET — SEC-064 The Mac worktree completion/mac-client at /private/tmp/mywardrobehelper-08b056f-m4/macos starts at 921f701. It owns Mac-specific commands/views, tag adjustments and Mac tests. Shared app composition/project/scheme edits are sequential through the coordinator after the iOS test harness integrates. Revert this unit to return to the native Mac baseline.
- [x] 2026-12-06 18:20 CET — Integrated BACKUP-001 component 4249882 on identical production sources. `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features` (177 tests), `cargo build --locked --release --all-features`, `git diff --check` and the CLI help/init/doctor/backup/export gates passed. `cargo test --quiet --locked --all-features --test backup_snapshots` passed 4/4 five times after the POSIX descriptor fix. A disposable restoration from the live-WAL snapshot verified content, integrity and foreign keys.
- [x] 2026-12-06 18:46 CET — IOS-001 integrated from component 0872e30. Both native and simulator test suites, four unsigned app builds, project/scheme lint, scripts/test_verify_local.sh and the dedicated iOS UI scheme exited 0. The simulator used mock HTTP and memory credentials. Revert SEC-062 to undo the client and UI fixture together.
- [x] 2026-12-06 18:46 CET — SEC-063 IOS-003 starts from the IOS-001 handoff at 5b54e9d (item client component 0872e30). Item media Swift source and tests belong to the item client. The coordinator retains the project, INFO and tracking paths. Revert SEC-063 together with its tests to restore the previous upload presentation.
- [x] 2026-12-06 18:47 CET — DATA-001 integrated from 2d983b2. The same backend checks malformed, missing and incompatible IDs for REST, MCP and web writes inside the write transaction. All 184 Rust tests, the four Rust gates, temporary-data CLI, OpenAPI validation and git diff --check passed. Revert SEC-055 to restore the previous validation as a unit.
- [x] 2026-12-06 18:47 CET — SEC-056 DATA-002 starts after SEC-055 on completion/correctness. The server owner holds services/repositories and adapters. Coordinator owns contracts/docs. Revert SEC-056 together with its tests.
- [x] 2026-12-06 18:50 CET — MAC-002 integrated the net Mac changes at 4c7c1d9 relative to 5b54e9d. V-APPLE-BUILD and V-CONTRACT passed on Xcode 27.2 and iOS 27.0, followed by the native window smoke and 19 authenticated backend actions on throwaway loopback port 57387. Native keyboard shortcuts, the isolated pasteboard, and file import behavior are documented in docs/MACOS.md. Revert SEC-064 to restore the prior shared navigation.
- [x] 2026-12-06 18:52 CET — DATA-002 integrated from 81d6ca5. Actual affected rows now control success for packing entry updates/deletes and session closes. The 39 focused service tests, two HTTP/MCP transport cases, four Rust gates and disposable CLI commands all exited 0. OpenAPI describes both possible 404 codes and their requested IDs. Revert SEC-056 to restore the previous nested semantics.
- [x] 2026-12-06 18:52 CET — SEC-057 DATA-003 follows verified SEC-056. The coordinator owns migration 0006, src/db/mod.rs expected tables, app startup hook, documentation and rollback. Media service and storage owners coordinate exact paths. Restore a pre-migration SQLite snapshot with its matching media/CA into a fresh root to roll back, or roll forward. No down-migration runs against user data.
- [x] 2026-12-06 18:58 CET — IOS-003 integrated from f76ed32 (second parent db58253). Per-file staging reports validation, atomic rejection or an uncertain transport outcome. V-APPLE-BUILD and hostless V-CONTRACT passed on both platforms. Three iPhone 18 Pro iOS 27 UI scenarios passed. Revert SEC-063 to restore the previous upload UI and staging behavior.
- [x] 2026-12-06 18:58 CET — SEC-065 REL-001 starts at the completed M5 integration commit. The coordinator owns the shared Xcode project, Info.plist, privacy manifest, app catalog, release verification and documentation on completion/item-client. An explicitly ad-hoc local copy can be used to inspect entitlements without a signing identity. Revert SEC-065 to restore prior project settings and assets while preserving the original bundle ID.

- [x] 2026-12-06 19:00 CET — DATA-003 reserves forward migration 0006, extends the locked Windows SDK bindings only for stable file-handle identity, and tests independent migration from version 5. The single project settings owner for SEC-065 has the app Info.plist and project file; privacy, icon and validation-script work use disjoint paths. Windows file identity was type-checked with Rust 1.95.0 and the Windows GNU target. Windows runtime evidence requires a Windows host. Reverting SEC-057 also removes its target-specific Cargo declaration.
- [x] 2026-12-06 19:10 CET — DATA-003 integrated from 4f0b0f3. Active uploads hold a shared file lock, stage hard links establish ownership, and durable intents make crash cleanup repeatable. Files still referenced or replaced after a deletion stay intact. All 206 Rust tests, release/CLI gates, nine storage tests and the ten real recovery cases passed. Rollback uses an independent pre-migration snapshot with matching media and CA; see docs/STORAGE.md.
- [x] 2026-12-06 19:10 CET — SEC-058 DATA-004 begins on completion/correctness at the SEC-057 integration. Item/trip normalization and effective PATCH values belong to the service owner. Public API/MCP, web, contract tests and documentation are coordinated. Revert SEC-058 as a unit to restore the previous validation without rewriting existing records.
- [x] 2026-12-06 19:11 CET — REL-001 integrated from 814b81d. Four artifact inspections passed for simulator Debug, generic iOS Release and native Mac Debug/Release. Both Mac effective entitlement inspections used ad-hoc identity only. All three actool platforms, plist/scheme lint, 48 Mac tests, 43 iOS hostless tests and three real iOS UI cases passed. Six derived icon sizes share a single opaque master. Revert SEC-065 for the prior app packaging.
- [x] 2026-12-06 19:15 CET — DATA-004 integrated from 87aa59c. The shared Gregorian validator accepts four-digit production years and validates actual calendar dates in all wardrobe writes and suggestions. Free-text packing days remain supported. All 214 Rust tests, including 26 targeted web cases, and V-RUST/V-CLI passed. Revert SEC-058 to undo this input validation without modifying saved data.
- [x] 2026-12-06 19:15 CET — SEC-059 WEB-001 starts on completion/correctness after SEC-058. Web owner controls src/web/mod.rs; template/status, shared error and correlation support, and public browser regression tests are assigned to disjoint owners. Coordinator owns docs and the real Chrome check on temporary loopback port 18792. Revert the SEC as a unit to restore the previous response presentation.
- [x] 2026-12-06 19:21 CET — WEB-001 integrated from e98cf79. HTML forms now show actionable errors with request IDs. Request logs carry static categories for unexpected internal failures. Status reads count data without invoking doctor or displaying filesystem/log content. Chrome verified the corrected form and redaction, all 219 Rust tests and V-CLI passed. Revert SEC-059 to restore the prior renderer.
- [x] 2026-12-06 19:21 CET — SEC-060 ANALYZE-001 follows SEC-059. Analyzer, process supervision, workspace recovery, permission profile and public error contracts use disjoint paths. The coordinator owns Cargo features, startup and docs. Two admitted blocking workers supervise standard Rust child processes. Windows enables native job and process functions on the existing locked dependency. Revert the SEC and its documented configuration together. All fixtures use disposable media and synthetic commands.
- [x] 2026-12-06 19:36 CET — SEC-060 integration found two boundary issues. A stalled upload could hold its slot before the command began, and Apple’s 60-second transport deadline could hide a server timeout. The API owner bounded the upload separately. The shared Apple networking owner gave photo analysis 130 seconds and verified the on-wire request and structured 504. The Unix process owner verified termination with a real synthetic child and descendant, including the macOS case where a finished process is the last process in its group.
- [x] 2026-12-06 19:42 CET — ANALYZE-001 integrated from 2f0ed05. The two-slot admission, separate upload and execution deadlines, shutdown and private workspace recovery were verified with real local processes and synthetic photos. The native sandbox test read the staged photo, denied the sibling and denied a verified listening port. Apple surfaces the structured 504. All Rust, CLI and unsigned Apple gates passed. SEC-060 carries no database migration. To roll back, stop the old analyzer, revert the unit and use the prior binary or CLI as documented in docs/CODEX_SETUP.md.
- [x] 2026-12-06 19:42 CET — SEC-066 CI-001 starts from integrated M4/M6 commit 2e5aa35. The completion/automation worktree at /private/tmp/mywardrobehelper-08b056f-m7/ci owns this unit. The dependency owner controls Cargo.toml, Cargo.lock, deny.toml, SQLite queries and the minimum SQLx test adaptations. The automation owner controls .github, verification scripts and docs/CI.md. The coordinator owns final local validation, ledgers and README links. Revert the workflow, pinned policy and compatibility changes together to roll back. Hosting requires explicit consent under the repository Git rules.
- [x] 2026-12-06 19:45 CET — On 2e5aa35 plus the CI patch, the lockfile-wide advisory check and cargo-deny 0.22.3 checks for advisories, licenses and allowed sources passed with the public RustSec database at 7720381. The updated bundled SQLite library opened the prior SQLx 0.8 database and preserved its synthetic record across migration, backup and export. The pinned workflow lint and script failure/cleanup self-test passed. Cross-compiling the native Windows test harness identified three existing Unix-only shell fixtures; the Windows test owner is narrowing their compile guards. The hosted workflow is pending explicit permission to publish the branch.
- [x] 2026-12-06 19:55 CET — The operator explicitly authorized publishing completion/integration to origin and running GitHub Actions. The Rust and Apple CI phases both exited 0 locally. The first coverage report measured 90.74% of Rust source lines. Four instrumented subprocesses whose fixtures deliberately clear the environment wrote private, generated profile data in the checkout. The harness owner is correcting their test working directories and coverage handling before publication.
- [x] 2026-12-06 19:58 CET — The local native Apple suite passed 48 macOS, 43 iOS and three UI tests, with all four release-product gates. All 245 standard Rust tests passed. A verified temporary Windows GNU toolchain type-checked the full crate and all test targets. The verification checkpoint incorporates component 5eae15b. CI-001 stays open until the run on GitHub finishes. In line with the operator’s local-first preference, only this necessary checkpoint will be published; subsequent documentation and tracking stay local.
- [x] 2026-12-06 20:05 CET — The final local Rust CI invocation produced 91.26% line coverage and left the checkout clean. The approved push of 3e66f05 started [Verify run 47688773681](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47688773681). The Windows process-tree regression passed on a native runner. The Apple job stopped before its test suites and the Linux job is still running.
- [x] 2026-12-06 20:12 CET — The individual Apple job log confirmed Xcode 27.2 and a failed lookup for a pre-created compatible iOS simulator. The harness owner reproduced the empty-device case locally and is extending simulator discovery to installed runtimes. A corrected hosted revision is necessary to verify this runner-specific behavior. The operator’s local-first preference continues to apply to all other work.
- [x] 2026-12-06 20:50 CET — The first hosted Linux run passed all 201 unit tests, then timed out in the two subprocess analysis integration tests. Windows completed its native job. The corrected Apple harness in 4127dff created a real iOS 27 simulator from an installed runtime with no visible devices and passed 48 macOS, 43 iOS and three UI tests. A separate local reproduction confirmed that the MCP connector remained alive after its server exited while stdin stayed open. CI-001 remains open while the connector, integration fixtures and Linux run are verified.
- [x] 2026-12-06 20:57 CET — The CI repair extends to the connector in `src/mcp/mod.rs` and its transport fixtures. Commit 1ef44d0 preserves pending replies after input closes, flushes response chunks and exits after remote EOF. The fixture applies deadlines to real pipe exchanges. On macOS, 19 targeted tests and strict Clippy passed. The full local Rust CI suite then passed, including the 60-second timeout, and reported 91.64% line coverage. Reverting the connector checkpoint restores the previous forwarding implementation and its tests without a wire or data migration.
- [x] 2026-12-06 21:11 CET — A disposable Ubuntu 24.04 arm64 VM reproduced the old integration hang on 3e66f05. The backend recorded the MCP initialize request, the fixture waited on its stdout pipe for over two minutes, and no initialized notification or analyzer invocation followed. The corrected macOS revision passed the complete local verification script with 246 ordinary Rust tests, 48 native macOS tests, 43 iOS contract tests and three iOS UI tests.
- [x] 2026-12-06 21:17 CET — After rebuilding the application crate in the same VM, both previously hanging tests passed on 1ef44d0. The full Linux suite also passed with a private umask. The guest's stock 0002 umask exposed seven test fixtures that created group-writable directories. Their test-only setup is being repaired. A separate Release smoke on port 18787 found an outdated expectation in the operator checklist. Health and login return 200, and anonymous server inventory correctly returns 401 `SESSION_REQUIRED`. The updated smoke passed.
- [x] 2026-12-06 21:20 CET — Checkpoint 883b3eb creates private fixture files and directories independently of the caller's umask. With the guest default 0002, the rebuilt Ubuntu binary passed all 201 unit and 45 integration tests. The slow deadline test passed separately in 60.16 seconds. On macOS, the two affected test modules passed all 17 tests with the same umask. The documented combined HTTP/MCP check and the unsigned Apple product matrix both exited 0.
- [x] 2026-12-06 21:22 CET — Local `cargo test --locked --all-features` passed 246 tests on macOS and Ubuntu. `scripts/verify_ci.sh rust` passed on the amended revision with 91.65% line coverage. The authorized integrated retry published the simulator, connector and private-fixture corrections together and started [Verify run 47697193409](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47697193409). The Ubuntu VM is stopped with its disposable disk available if a runner needs further diagnosis.
- [x] 2026-12-06 21:32 CET — SEC-066 CI-001 completed on hosted revision 883b3eb. Linux, Apple and Windows all passed. The hosted Apple harness created its simulator. The Linux coverage report measured 91.60% of lines. All subsequent documentation and tracking commits stay local. [Hosted results](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47697193409)
- [x] 2026-12-06 21:32 CET — SEC-067 DOC-001 starts from 8009daa after the hosted run passed. The coordinator owns the guides and tracking, including only the scoped iOS instruction hunks. To roll back, revert this documentation unit. The verified application revision is 883b3eb.
- [x] 2026-12-06 21:34 CET — The native Ubuntu test VM was deleted after hosted verification, reclaiming approximately 4.5 GiB. Its remaining 2.43 GiB of disposable downloads and fixtures were moved to Trash for reversible cleanup. The private VM path is gone.
- [x] 2026-12-06 21:37 CET — SEC-067 DOC-001 completed. All 29 required P0/P1 tasks passed their acceptance gates. Eleven P2 enhancements remain deferred. The documentation and final ledgers stay local on completion/integration. The software and workflows are the same as hosted revision 883b3eb.

## Surprises and discoveries

- 2026-12-06 — Concurrent backup and reference-write fixtures exposed sporadic SQLite I/O failures. Existing checks opened independent file descriptors on the live SQLite database and its sidecars. Closing such a descriptor can release another connection's POSIX advisory locks in the same process. BACKUP-001 now also owns the narrowly scoped metadata checks in src/db/mod.rs and src/infra/private_fs.rs, preserving owner, permissions and no-link validation. The corrected build passed 25 repeated cross-process runs with 200 competing mutations. [SQLite locking and file descriptors](https://www.sqlite.org/howtocorrupt.html#posix_advisory_locks_canceled_by_a_separate_thread_doing_close_)


- 2026-12-06 — A disposable Chrome session verified real browser forms for AUTH-003. The M2 interoperability run used a pinned Swift session against the integrated Rust HTTPS listener, including approval through the authenticated CSRF-protected form. A private temporary SQLite database contained the created item and one closed device lease.

- 2026-12-06 — A fresh Rust 1.95.0 Release target on macOS 27 with Xcode 27.2 reproduced an unaligned Mach-O string table when loading `sqlx-macros` (exit 101). Keeping symbols only in that host macro made the normal Release build pass. The shipped executable retains its existing profile. To revisit on a newer linker, remove the package-specific profile override and rerun a fresh Release build.

- The repository has a real, tested Rust application and a broad iOS client despite an empty `TODO.md`; tracking emptiness was not completion evidence.
- The only Apple target already advertises native macOS, but repository documentation mentions only iOS and the target does not compile on Mac.
- Pairing/session tables and UI are implemented, but normal data operations do not consume them. This is a control-flow security gap, not just missing documentation.
- An idle/concurrent-server backup probe produced a valid one-item database and no WAL file. Backup corruption was therefore not reproduced; the unresolved issue is snapshot guarantees under a forced concurrent write.
- Project settings contain an ATS local-network key, while the audited built Info.plist did not. Release acceptance must inspect the built product rather than trusting project text.
- The app target supports visionOS in settings, but no visionOS runtime is installed and no product requirement mentions it. It is not a claimed platform in this plan.
- Interactive browser QA was blocked because the in-app browser controller was unavailable; curl proved HTTP behavior but not DOM/forms/accessibility.

## Decision log

### 2026-12-06 — Shared v1 protocol

`docs/V1_CONTRACT.md` records route policies, P-256 challenge proof, operator-mediated enrollment, TLS server verification and re-pairing, lease expiry and revocation, CSRF, PATCH, media and errors. The operator selected HTTPS in the single backend binary over a separate local proxy. Legacy credentials require re-enrollment because their original channel cannot be authenticated retrospectively. AUTH-001 and AUTH-002 implement and verify this boundary. The single M1 owner must reopen the contract before any incompatible change.

### 2026-12-06 — M1 and M2 Apple verification ownership

The original verification table required the native app build before MAC-001 could start, and required the Apple tests before TEST-APPLE-001 could create them. The task cards and milestone criteria already assign each result to an owner. PLAT-001 verifies settings and iOS builds. CON-001 verifies the interface decisions. TEST-APPLE-001 and CON-002 must run the shared model/transport tests on both operating systems. MAC-001 must pass native app Debug and Release, and final integration must repeat all four app builds and both test runs. The first successful native application builds are recorded under MAC-001.

### 2026-07-15 — PLAN-D01: API/security before client feature parallelism

Stabilize the v1 interface and executable fixtures before platform worktrees split, and enforce authenticated-session behavior before dependent product features. Evidence is the audited Rust/OpenAPI/Swift drift plus ordinary anonymous routes. Alternative rejected: fix visible client screens first and adapt later; it would encode the current insecure/drifting interface twice. The completion coordinator may revisit only if M1 evidence invalidates the shared-contract boundary.

### 2026-07-15 — PLAN-D02: Existing target is the Mac starting point

Treat the existing native-macOS-declared SwiftUI target as the intended Mac client, while limiting required capability to the PLAT-001 matrix. Evidence is `SUPPORTED_PLATFORMS` plus the absence of another Mac target or product definition. Alternative rejected for now: invent a separate AppKit target or full web-parity product without evidence. The Apple architecture owner may revisit during PLAT-001 only if a tested shared-target constraint prevents the accepted subset.

### 2026-07-15 — PLAN-D03: Proof/session outcome, not mandated transport technology

Require credential possession, server authenticity, confidentiality within the accepted LAN threat model, replay resistance, expiry, revocation, and protected requests, but let M1 select the smallest compatible design. Evidence is plaintext enrollment/session flow and certificate-text fingerprint comparison. Full mTLS, on-device key generation, and a loopback-only interim are the considered alternatives; current docs call the first two future refinements. If M1 cannot protect hostile-LAN enrollment/session traffic compatibly, keep the supported interim loopback-only and document the residual risk. The M1 security owner may revisit when the threat model and migration fixtures are reviewed.

### 2026-07-15 — PLAN-D04: Single owner for shared contracts and Xcode metadata

Do not allow parallel edits to the central Rust API/service files, OpenAPI, Swift transport/models, or Xcode project. Evidence is the current monolithic service/shared-target layout and cross-language drift. Alternative rejected: broad concurrent ownership with merge-time reconciliation. Parallel speed is recovered after platform and contract boundaries exist. The completion coordinator may relax one path only after an integrated boundary and ownership table prove it disjoint.

### 2026-07-15 — PLAN-D05: Conservative backup scope

Require a snapshot-consistent SQLite backup and honest export boundary, while preserving the documented separate media-tree backup. Evidence is the current `fs::copy` implementation, the successful active-server probe, and documentation that media is separate. Alternatives are a full archive/restore product or leaving snapshot behavior unproved; both are rejected for required scope, with the former remaining P2. The persistence owner may revisit only after a product decision promotes BACKUP-002.

### 2026-07-15 — PLAN-D06: First implementation unit is contract stabilization

Use SEC-045 for BASE-001, BASE-002, PLAT-001, CON-001, TEST-APPLE-001, and CON-002 as one bounded shared-contract milestone. Evidence is Prompt 2's required first-milestone scope and the dependency of every client/security branch on frozen fixtures. Alternatives were a standalone Clippy milestone or runtime auth first; both leave dependent interfaces unstable. The three mechanical Clippy corrections are its explicit gate prerequisite and the only non-contract source edits allowed. Runtime authorization, PATCH behavior, media implementation, persistence, and UI remain later tasks. The completion coordinator may revisit only if SEC-045 cannot produce a green contract-test boundary without broader product behavior.

### 2026-07-15 — PLAN-D07: Four disjoint Prompt-3 lanes immediately after contracts

Start server AUTH-001, iOS IOS-002, macOS MAC-001, and quality QA-001 from the same integrated M1 commit under the explicit path table. Evidence is Prompt 3's immediate post-contract worktree precondition and the audited separable runtime/view/tooling paths. Alternative rejected: delay every Apple/quality branch until after PATCH/media, which would make Prompt 3 non-executable as written. The completion coordinator may revisit if a branch discovers that its claimed path requires a frozen model/schema or another lane's exclusive file; that branch stops and records a central change request.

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
  curl --fail --silent --location http://127.0.0.1:18787/ >/dev/null
  test "$(curl --silent --show-error --output "$runtime_root/anonymous-info.json" --write-out '%{http_code}' http://127.0.0.1:18787/api/v1/server-info)" = 401
  jq -e '.error.code == "SESSION_REQUIRED"' "$runtime_root/anonymous-info.json" >/dev/null
  ./target/release/mywardrobehelper --data-dir "$runtime_root/data" --host 127.0.0.1 --port 18787 mcp connect </dev/null
)
```

The health endpoint and login page respond on loopback. Anonymous requests for server details return HTTP 401 with `SESSION_REQUIRED`. The bridge connects and exits after stdin closes. The committed JSON-RPC fixtures exercise the negotiated session and actual tool calls.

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
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0' -derivedDataPath "$ios_tests" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO -parallel-testing-enabled NO test
  xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=macOS,arch=arm64' -derivedDataPath "$mac_tests" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO -parallel-testing-enabled NO test
)
```

Expected after TEST-APPLE-001 inside SEC-045: both contract/model commands exit 0 without requiring unrelated UI behavior. MAC-001 later makes the complete native app build and its platform-adapter tests pass. At baseline both test commands exit 66 because the scheme has no test action, and the ordinary Mac app build separately exits 65. Before a future run, rediscover destinations and update this living plan if iPhone 17 Pro / iOS 26.5 is no longer installed.

### Prompt-3 quality harness after QA-001

```bash
bash -n scripts/verify_local.sh
scripts/verify_local.sh
```

Both commands exit 0. The verification script runs the Rust, contract and Apple suites with disposable state. `scripts/test_verify_local.sh` checks that an injected failure preserves its exit status and removes its temporary files and simulator.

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

- 2026-12-06 16:20 CET | exit 0 | `cargo test --locked --all-features imported_external_item_suggestion` (4 passed), `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features` (83 unit + 2 integration), `cargo build --locked --release --all-features`, `cargo run --locked -- help`, and V-DOC-DIFF. The latter also required correcting four old absolute links and replacing placeholder Xcode commands with the repository's unsigned build procedure.
- 2026-12-06 16:22 CET | exit 0 | `rustup show active-toolchain`, `cargo metadata --no-deps --format-version 1`, V-RUST (including a second Release build in a fresh temporary `CARGO_TARGET_DIR`), CLI help and V-DOC-DIFF. The pinned compiler is 1.95.0. Temporary-data commands in the Fresh data and Loopback sections passed, including three migrations, SQLite integrity, backup, export, logs, HTTP health/home/server-info and MCP initialize/list/health. The optional Codex executable was excluded from the smoke process.
- 2026-12-06 16:22 CET | exit 0 | Xcode project/workspace discovery and syntax checks from `AGENTS.md`; Xcode 27.2 (27B52), Swift 6.4.2. The two iOS commands in “Unsigned Apple builds” passed with clean temporary DerivedData, scheme `MyWardrobeHelperiOS`, Debug `generic/platform=iOS Simulator`, Release `generic/platform=iOS`, and both code signing flags set to NO.
- 2026-12-06 16:24 CET | exit 0 | Repeated project/workspace discovery, plist/XML checks and unsigned iOS Debug/Release on the PLAT-001 settings. The destination list contains no visionOS; `platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0` resolves. Both native application commands in “Unsigned Apple builds” exit 65 on `ConnectionViewModel.swift:3` (UIKit) as tracked by MAC-001.
- 2026-12-06 16:35 CET | exit 0 | V-CONTRACT's two Xcode test commands on Xcode 27.2 (27B52), scheme `MyWardrobeHelperiOS`, Debug, with unsigned settings and fresh temporary DerivedData. Three XCTest cases passed on each of `platform=macOS,arch=arm64` and `platform=iOS Simulator,name=iPhone 18 Pro,OS=27.0`. Generic iOS Simulator Debug and iOS device Release app builds, `plutil -lint`, scheme `xmllint --noout`, and discovery also passed.

- 2026-12-06 16:55 CET | exit 0 | `cargo test --locked --all-features contract_` (7), the V-RUST commands (86 unit and 6 integration tests), `cargo run --locked -- help`, `jq empty openapi/openapi.json`, V-DOC-DIFF and Xcode project lint. V-CONTRACT passed seven XCTest cases each on native arm64 and the iPhone 18 Pro iOS 27 simulator. The unsigned iOS device Release and simulator Debug builds passed. Roll back the direct serde_path_to_error declaration and matching lockfile entry with SEC-045; the selected crate version was already present transitively.

- 2026-12-06 | exit 0 | `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked --all-features`, `cargo build --locked --release --all-features`, `cargo run --locked -- help`, `scripts/verify_local.sh`, `scripts/verify_apple_release.sh` and the lint, Rust and Apple CI phases. The three jobs passed on 883b3eb. [Hosted run and coverage artifact](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47697193409)
- 2026-12-06 | exit 0 | V-DOC-DIFF, the HTTP and combined HTTP/MCP command blocks on port 18787, the 19-guide link and snippet check, and live comparisons with the Release binary using disposable data. The checks matched 43 documented HTTP operations across 29 path patterns and the 26 MCP tools. `git diff --check` and `git diff --cached --check` passed. The final implementation register records the SEC-067 documentation scope.
- 2026-12-07 | exit 0 | Xcode 27.2 built the Debug app from `6c5bd43` with the development team selected locally. On a physical iPhone 17 running iOS 27.2.1, `xcrun devicectl` installed and launched MyWardrobeHelper 1.0 (build 1). The device’s app and process listings confirmed the version and the running process.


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

Milestones M1 through M6 have integrated. The Rust server now validates tri-state updates, authenticates device sessions over HTTPS, bounds uploads and photo-analysis work, recovers interrupted media operations and produces consistent SQLite snapshots. Both Apple clients support item editing and navigation. The unsigned iOS and macOS release products passed inspection. The implementation register records the acceptance evidence for these milestones. [Implementation register](IMPLEMENTED.md)

For M7, revision 883b3eb passed the hosted Linux, Apple and Windows jobs. The Linux job measured 91.60% Rust line coverage and the local macOS run measured 91.65%. On both systems, 246 ordinary Rust tests and a separate real 60-second timeout test passed. The native Apple suite passed 48 tests. The iOS simulator passed 43 contract and three UI tests, and four unsigned products passed inspection. Windows passed its native child-process termination test. [Hosted verification](https://github.com/andybozy/MyWardrobeHelper/actions/runs/47697193409)

The operator and developer guides were checked against 43 HTTP operations and 26 MCP tools. Disposable data exercised login, device authority, both MCP transports, backup, export and snapshot recovery. All 117 local links and 51 anchors in the 19 checked guides resolved. Eleven P2 enhancements remain deferred in the backlog. The final two tracking and documentation units were local at the close of M7. [Task index](TASKS.md)
