#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."

usage() {
    printf 'Usage: %s lint | rust [coverage-directory] | apple\n' "$0" >&2
    exit 2
}

scratch="$(mktemp -d "${TMPDIR:-/tmp}/mywardrobehelper-ci.XXXXXX")"
cleanup() {
    local status=$? cleanup_status=0
    rm -r -- "$scratch" || cleanup_status=$?
    if [[ "$status" -eq 0 ]]; then
        status=$cleanup_status
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$scratch/bin"

install_tool() {
    local tool="$1" platform name_platform name digest url archive entry
    platform="$(uname -s)-$(uname -m)"
    while IFS=$'\t' read -r name_platform name digest url; do
        if [[ "$name_platform" == "$platform" && "$name" == "$tool" ]]; then
            archive="$scratch/$tool.tar.gz"
            printf 'Fetching pinned %s for %s.\n' "$tool" "$platform"
            curl --proto '=https' --proto-redir '=https' --tlsv1.2 -fsSL --retry 2 -o "$archive" "$url"
            printf '%s  %s\n' "$digest" "$archive" | shasum -a 256 -c -
            entry="$(tar -tzf "$archive" | awk -F/ -v tool="$tool" '$NF == tool { print }')"
            if [[ -z "$entry" || "$entry" == *$'\n'* ]]; then
                printf 'Archive for %s does not contain exactly one executable.\n' "$tool" >&2
                return 1
            fi
            tar -xOzf "$archive" "$entry" > "$scratch/bin/$tool"
            chmod 700 "$scratch/bin/$tool"
            return 0
        fi
    done < scripts/verify_ci_tools.tsv
    printf 'No pinned %s download for %s.\n' "$tool" "$platform" >&2
    return 1
}

check_history() {
    if [[ "$(git rev-parse --is-shallow-repository)" != false ]]; then
        printf 'The history check requires a complete Git clone.\n' >&2
        return 1
    fi
    local status=0 report="$scratch/secrets.json"
    "$scratch/bin/gitleaks" git --log-opts='--all' --no-banner --redact=100 \
        --report-format json --report-path "$report" --exit-code 23 . >"$scratch/gitleaks.log" 2>&1 || status=$?
    case "$status" in
        0) printf 'Gitleaks passed across the complete available Git history.\n' ;;
        23)
            printf 'Gitleaks found possible secrets. Review the referenced file and revision locally.\n' >&2
            jq -r '.[] | [.RuleID, .Commit, .File, .StartLine] | @tsv' "$report" >&2
            return "$status"
            ;;
        *)
            printf 'Gitleaks could not complete its history scan (exit %s).\n' "$status" >&2
            return "$status"
            ;;
    esac
}

check_rust() {
    local coverage_dir="$1" command
    install_tool cargo-deny
    install_tool cargo-llvm-cov
    install_tool gitleaks
    check_history
    "$scratch/bin/cargo-deny" --locked check advisories licenses sources
    cargo fmt --all -- --check
    cargo clippy --locked --all-targets --all-features -- -D warnings
    jq empty openapi/openapi.json

    mkdir -p "$coverage_dir" "$scratch/rust-tmp" "$scratch/stub"
    printf '#!/bin/sh\nexit 1\n' >"$scratch/stub/codex"
    chmod 700 "$scratch/stub/codex"
    export PATH="$scratch/stub:$PATH"
    while IFS= read -r setting; do
        unset "$setting"
    done < <(compgen -v MYWARDROBEHELPER_)

    # Cover the normal suite and one named slow synthetic deadline regression.
    local coverage=(env TMPDIR="$scratch/rust-tmp" "$scratch/bin/cargo-llvm-cov" llvm-cov)
    export CARGO_LLVM_COV_TARGET_DIR="$scratch/llvm-target"
    "${coverage[@]}" --locked --all-features --workspace --remap-path-prefix --no-report
    "${coverage[@]}" --locked --all-features --test analysis_process --remap-path-prefix --no-report \
        -- --ignored --exact production_analysis_deadline_returns_504_and_cleans_the_process_group
    "${coverage[@]}" report --remap-path-prefix --lcov --output-path "$coverage_dir/lcov.info"
    "${coverage[@]}" report --remap-path-prefix | tee "$coverage_dir/summary.txt"
    cargo build --locked --release --all-features
    cargo run --locked -- help
    for command in init doctor backup export; do
        cargo run --locked -- --data-dir "$scratch/data" --host 127.0.0.1 "$command"
    done
    cargo run --locked -- --data-dir "$scratch/data" --host 127.0.0.1 logs recent
}

case "${1:-}" in
    lint)
        [[ "$#" -eq 1 ]] || usage
        install_tool actionlint
        for script in scripts/*.sh; do
            bash -n "$script"
        done
        "$scratch/bin/actionlint"
        ;;
    rust)
        [[ "$#" -le 2 ]] || usage
        check_rust "${2:-"$scratch/coverage"}"
        ;;
    apple)
        [[ "$#" -eq 1 ]] || usage
        xcodebuild -version
        scripts/verify_local.sh --apple-tests
        scripts/verify_apple_release.sh
        ;;
    *) usage ;;
esac
