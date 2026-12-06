# Continuous integration

The Verify workflow defines a Linux job for Rust checks, an Apple silicon job for native client tests and builds, and a Windows Server 2025 job for the process-tree regression. Each job has read-only repository access. The workflow retains Rust coverage for seven days.

From a complete local checkout, run the same checks as CI.

```bash
scripts/verify_ci.sh lint
scripts/verify_ci.sh rust
scripts/verify_ci.sh apple
```

The lint and Rust phases use versioned public tool releases with the SHA-256 digests in `scripts/verify_ci_tools.tsv`. They unpack the executables into a temporary directory. The Rust phase requires the pinned toolchain and its LLVM coverage component.

```bash
rustup toolchain install 1.95.0 --profile minimal --component clippy --component rustfmt --component llvm-tools-preview
```

The Rust phase scans all reachable Git history. Use a nonshallow clone for full results. The check fails on shallow history. Review reported file names and commits locally. The Rust phase refreshes the public RustSec database, enforces the Cargo policy in `deny.toml`, and runs the normal test suite with coverage, followed by the named 60-second synthetic analyzer deadline test. The normal suite includes OpenAPI and wire fixtures, fresh SQLite initialization, and upgrades from prior SQLx migration versions. Coverage is report-only until hosted baseline measurements support a floor. To retain the LCOV and text reports locally, run `scripts/verify_ci.sh rust "$PWD/target/ci-coverage"`.

The Apple phase requires Xcode 27.2 and a compatible iOS simulator runtime. It can create a test simulator on a runner with an empty device list. On its hosted runner, GitHub Actions downloads the runtime for the selected Xcode SDK only when no installed arm64 iOS runtime meets the app deployment target. It runs the native Mac and iOS contract suites, then the iOS UI suite on a fresh simulator. The release checker runs the unsigned iOS and Mac build matrix and inspects the actual products. Both scripts remove their temporary build products, and the test runner removes the simulator it created. The [GitHub runner image inventory](https://github.com/actions/runner-images/blob/main/images/macos/xcode-27-arm64-Readme.md) lists the hosted Xcode path and simulator runtimes.


## Native Windows check

Run the Windows process-tree case on a native Windows host with Git Bash. The workflow checks the named test result so that a filter which selects zero tests fails the job.

```bash
rustup toolchain install 1.95.0 --profile minimal
cargo test --locked --all-features --lib infra::codex_item_analyzer::process::windows::tests::timeout_kills_synthetic_descendant_tree -- --exact
```

The Windows helper compile check on macOS only validates Rust types. Native runtime evidence comes from executing this test on Windows. The [Windows runner image inventory](https://github.com/actions/runner-images/blob/main/images/windows/Windows2025-Readme.md) lists the available build tools.

## Dependency updates

Review crates, GitHub Actions and downloaded CI tools monthly. Review a new applicable RustSec advisory when it is reported. Use a focused change for each update. For a crate, update its exact lockfile entry and review the reverse dependencies with `cargo tree --locked -i "$crate"` after setting `crate` to the crate being updated. For an Action, resolve the chosen release tag to its full commit SHA. For a CI binary, update the versioned asset URL and its independently verified SHA-256 for each supported host. Review the upstream changes and run all three CI phases before merging. Changes require review and a passing Verify run.
