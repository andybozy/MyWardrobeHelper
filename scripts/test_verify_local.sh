#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
fixture_root="$(mktemp -d "${TMPDIR:-/tmp}/mywardrobehelper-verify-test.XXXXXX")"
trap 'rm -r -- "$fixture_root"' EXIT
mkdir "$fixture_root/bin" "$fixture_root/throw away"

cat > "$fixture_root/bin/tool" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
tool="${0##*/}"
printf '%s %s\n' "$tool" "$*" >> "$VERIFY_TEST_TRACE"
case "$tool" in
    cargo)
        if [[ "$1" == clippy && "$VERIFY_TEST_CASE" == early ]]; then
            printf 'fixture Clippy diagnostic\n' >&2
            exit 29
        fi
        if [[ "${*: -1}" == doctor ]]; then
            [[ "$*" == *" --data-dir $TMPDIR/"*"*/data "* ]]
            [[ -z "${MYWARDROBEHELPER_DATA_DIR:-}" ]]
            [[ "$(command -v codex)" == "$TMPDIR/"*"/bin/codex" ]]
        fi
        ;;
    xcodebuild)
        if [[ "${*: -1}" == -showdestinations ]]; then
            cat <<'DESTINATIONS'
Destinations compatible with the "MyWardrobeHelperiOS" scheme:
    { platform:macOS, arch:arm64, name:My Mac }
    { platform:iOS Simulator, id:dvtdevice-DVTiOSDeviceSimulatorPlaceholder, name:Any iOS Simulator Device }
    { platform:iOS Simulator, id:22222222-2222-2222-2222-222222222222, OS:27.0, name:iPhone }
Destinations incompatible with the "MyWardrobeHelperiOS" scheme:
    { platform:iOS Simulator, id:11111111-1111-1111-1111-111111111111, OS:28.0, name:iPhone }
DESTINATIONS
        elif [[ "$*" == *platform=iOS\ Simulator,id=* ]]; then
            [[ "$*" == *platform=iOS\ Simulator,id=33333333-3333-3333-3333-333333333333* ]]
            if [[ "$VERIFY_TEST_CASE" == ui ]]; then
                if [[ "$*" == *"-scheme MyWardrobeHelperUITests "* ]]; then
                    printf 'fixture UI test diagnostic\n'
                    exit 74
                fi
                exit 0
            fi
            printf 'fixture XCTest diagnostic\n'
            exit 73
        fi
        ;;
    xcrun)
        case "$2" in
            list)
                printf '%s\n' '{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-28-0":[{"udid":"11111111-1111-1111-1111-111111111111","deviceTypeIdentifier":"fixture-incompatible","isAvailable":true}],"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"udid":"22222222-2222-2222-2222-222222222222","deviceTypeIdentifier":"fixture-compatible","isAvailable":true}]}}'
                ;;
            create)
                [[ "$4" == fixture-compatible && "$5" == com.apple.CoreSimulator.SimRuntime.iOS-27-0 ]]
                printf '%s\n' 33333333-3333-3333-3333-333333333333
                ;;
            delete)
                [[ "$3" == 33333333-3333-3333-3333-333333333333 ]]
                ;;
            *) exit 99 ;;
        esac
        ;;
esac
STUB
chmod +x "$fixture_root/bin/tool"
for name in cargo xcodebuild xcrun plutil xmllint; do
    ln -s tool "$fixture_root/bin/$name"
done

export PATH="$fixture_root/bin:$PATH"
export TMPDIR="$fixture_root/throw away"
export MYWARDROBEHELPER_DATA_DIR="$fixture_root/outside-data"
export VERIFY_TEST_TRACE="$fixture_root/trace"

check_failure() {
    local expected="$1" diagnostic="$2" status=0
    shift 2
    : > "$VERIFY_TEST_TRACE"
    scripts/verify_local.sh "$@" > "$fixture_root/output" 2>&1 || status=$?
    if [[ "$status" -ne "$expected" ]] || ! grep -Fq "$diagnostic" "$fixture_root/output"; then
        cat "$fixture_root/output" >&2
        printf 'Expected exit %s and the child diagnostic, got exit %s.\n' "$expected" "$status" >&2
        exit 1
    fi
    if [[ -n "$(ls -A "$TMPDIR")" || -e "$MYWARDROBEHELPER_DATA_DIR" ]]; then
        printf 'The verification run left temporary files or used the configured data directory.\n' >&2
        exit 1
    fi
}

export VERIFY_TEST_CASE=early
check_failure 29 'fixture Clippy diagnostic'
if grep -Eq '^cargo test |^cargo build |^xcodebuild ' "$VERIFY_TEST_TRACE"; then
    printf 'Verification continued after Clippy failed.\n' >&2
    exit 1
fi

export VERIFY_TEST_CASE=late
check_failure 73 'fixture XCTest diagnostic'
grep -Fxq 'xcrun simctl delete 33333333-3333-3333-3333-333333333333' "$VERIFY_TEST_TRACE"
export VERIFY_TEST_CASE=ui
check_failure 74 'fixture UI test diagnostic'
grep -Fxq 'xcrun simctl delete 33333333-3333-3333-3333-333333333333' "$VERIFY_TEST_TRACE"
check_failure 74 'fixture UI test diagnostic' --apple-tests
if grep -Eq '^cargo |^xcodebuild .* build$' "$VERIFY_TEST_TRACE"; then
    printf 'Apple test phase repeated Rust gates or a separate app build.\n' >&2
    exit 1
fi
grep -Fxq 'xcrun simctl delete 33333333-3333-3333-3333-333333333333' "$VERIFY_TEST_TRACE"
printf 'Verification failure propagation, Apple phase and cleanup passed.\n'
