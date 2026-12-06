# Local verification

From any checkout, run the verification script with the Rust toolchain pinned in `rust-toolchain.toml`, the locked crates in the local Cargo cache, and Xcode set up for an Apple silicon Mac. The script also uses `jq`, `plutil` and `xmllint`.

```bash
scripts/verify_local.sh
```

The script runs Rust formatting, Clippy, tests and a Release build, then runs the CLI against fresh data. It validates OpenAPI and Xcode file syntax, builds the unsigned iOS app in Debug and Release, and runs the shared contract tests on native macOS and iOS. The `MyWardrobeHelperUITests` scheme also launches the app in the disposable simulator, navigates the item list and verifies edits against a synthetic wardrobe. The Rust suite exercises the HTTP, MCP and serialization fixtures. The script prints each command and its diagnostics, and returns the first failing command's exit status.

Apple discovery uses the scheme's compatible destinations and the installed Core Simulator devices. The script selects the latest compatible iOS runtime, preferring an iPhone when available, and creates a fresh simulator from that device type and runtime. If no devices exist, it selects an installed runtime that meets the app deployment target, creates a compatible device, and confirms that Xcode can use it. It deletes the temporary simulator and data on exit. Each Apple build or test uses its own temporary DerivedData. Cargo's cache and target directory are reusable. To select a separate target directory, set `CARGO_TARGET_DIR` when invoking the script.

Cargo runs offline. The CLI smoke clears runtime environment settings and replaces the optional Codex readiness probe with a local stub. Apple code signing and automatic package resolution are disabled. The native macOS app builds have their own [Debug and Release gates](../EXECUTION_PLAN.md#unsigned-apple-builds).

The shell self-test uses local stubs to verify early and late exit codes, diagnostics and cleanup. It requires Bash and `jq`.

```bash
bash -n scripts/verify_local.sh
bash -n scripts/test_verify_local.sh
scripts/test_verify_local.sh
```

Run `scripts/verify_local.sh --apple-tests` for the two contract suites and the iOS UI tests on their own. The CI Apple phase combines them with release product inspection. Linux runs Rust coverage, migrations and transport tests, and Windows runs the native process-tree regression. [CI commands](CI.md)
