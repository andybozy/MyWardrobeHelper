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
        if [[ "$1" == -downloadPlatform ]]; then
            [[ "$*" == '-downloadPlatform iOS -buildVersion 27.2 -architectureVariant arm64' ]]
            touch "$VERIFY_TEST_TRACE.downloaded"
        elif [[ "${*: -1}" == -showdestinations ]]; then
            cat <<'DESTINATIONS'
Destinations compatible with the "MyWardrobeHelperiOS" scheme:
    { platform:macOS, arch:arm64, name:My Mac }
    { platform:iOS Simulator, id:dvtdevice-DVTiOSDeviceSimulatorPlaceholder, name:Any iOS Simulator Device }
DESTINATIONS
            case "$VERIFY_TEST_CASE" in
                runtime|old-runtime|hosted-runtime)
                    if [[ -e "$VERIFY_TEST_TRACE.created" ]]; then
                        printf '%s\n' '    { platform:iOS Simulator, id:33333333-3333-3333-3333-333333333333, OS:27.2, name:iPhone 18 Pro }'
                    fi
                    ;;
                *)
                    printf '%s\n' '    { platform:iOS Simulator, id:22222222-2222-2222-2222-222222222222, OS:27.0, name:iPhone }'
                    ;;
            esac
            printf '%s\n' 'Destinations incompatible with the "MyWardrobeHelperiOS" scheme:' \
                '    { platform:iOS Simulator, id:11111111-1111-1111-1111-111111111111, OS:28.0, name:iPhone }'
        elif [[ "$*" == *'-showBuildSettings -json' ]]; then
            printf '%s\n' '[{"target":"MyWardrobeHelperiOS","buildSettings":{"IPHONEOS_DEPLOYMENT_TARGET":"27.1"}}]'
        elif [[ "$*" == *platform=iOS\ Simulator,id=* ]]; then
            [[ "$*" == *platform=iOS\ Simulator,id=33333333-3333-3333-3333-333333333333* ]]
            if [[ "$VERIFY_TEST_CASE" == ui || "$VERIFY_TEST_CASE" == runtime || "$VERIFY_TEST_CASE" == hosted-runtime ]]; then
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
        if [[ "$*" == '--sdk iphonesimulator --show-sdk-version' ]]; then
            printf '%s\n' 27.2
            exit 0
        fi
        case "$2" in
            list)
                case "${4:-}" in
                    devices)
                        if [[ "$VERIFY_TEST_CASE" == runtime || "$VERIFY_TEST_CASE" == old-runtime || "$VERIFY_TEST_CASE" == hosted-runtime ]]; then
                            printf '%s\n' '{"devices":{}}'
                        else
                            printf '%s\n' '{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-28-0":[{"udid":"11111111-1111-1111-1111-111111111111","deviceTypeIdentifier":"fixture-incompatible","isAvailable":true}],"com.apple.CoreSimulator.SimRuntime.iOS-27-0":[{"udid":"22222222-2222-2222-2222-222222222222","deviceTypeIdentifier":"fixture-compatible","isAvailable":true}]}}'
                        fi
                        ;;
                    runtimes)
                        if [[ "$VERIFY_TEST_CASE" == old-runtime || (
                            "$VERIFY_TEST_CASE" == hosted-runtime && ! -e "$VERIFY_TEST_TRACE.downloaded"
                        ) ]]; then
                            printf '%s\n' '{"runtimes":[{"identifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-5","version":"26.5","isAvailable":true,"supportedArchitectures":["arm64"]},{"identifier":"com.apple.CoreSimulator.SimRuntime.iOS-28-0","version":"28.0","isAvailable":true,"supportedArchitectures":["x86_64"]}]}'
                        else
                            printf '%s\n' '{"runtimes":[{"identifier":"com.apple.CoreSimulator.SimRuntime.iOS-27-2","version":"27.2","isAvailable":true,"supportedArchitectures":["arm64"]}]}'
                        fi
                        ;;
                    devicetypes)
                        printf '%s\n' '{"devicetypes":[{"identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro","productFamily":"iPhone","minRuntimeVersionString":"27.2.0","maxRuntimeVersionString":"65535.255.255"}]}'
                        ;;
                    *) exit 99 ;;
                esac
                ;;
            create)
                if [[ "$VERIFY_TEST_CASE" == runtime || "$VERIFY_TEST_CASE" == hosted-runtime ]]; then
                    [[ "$4" == com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro && "$5" == com.apple.CoreSimulator.SimRuntime.iOS-27-2 ]]
                    touch "$VERIFY_TEST_TRACE.created"
                else
                    [[ "$4" == fixture-compatible && "$5" == com.apple.CoreSimulator.SimRuntime.iOS-27-0 ]]
                fi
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
    rm -f -- "$VERIFY_TEST_TRACE.created" "$VERIFY_TEST_TRACE.downloaded"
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
export GITHUB_ACTIONS=true RUNNER_ENVIRONMENT=github-hosted MWH_CI_INSTALL_IOS_RUNTIME=true
export VERIFY_TEST_CASE=runtime
check_failure 74 'fixture UI test diagnostic' --apple-tests
grep -Fxq 'xcrun simctl list -j runtimes available' "$VERIFY_TEST_TRACE"
grep -Fxq 'xcrun simctl list -j devicetypes' "$VERIFY_TEST_TRACE"
grep -Fxq 'xcrun simctl delete 33333333-3333-3333-3333-333333333333' "$VERIFY_TEST_TRACE"

if grep -q '^xcodebuild -downloadPlatform ' "$VERIFY_TEST_TRACE"; then
    printf 'Verification downloaded a runtime despite an available compatible runtime.\n' >&2
    exit 1
fi

unset RUNNER_ENVIRONMENT
export VERIFY_TEST_CASE=old-runtime
check_failure 1 'No compatible iOS simulator runtime at deployment target 27.1 or later.' --apple-tests
if grep -q '^xcrun simctl create ' "$VERIFY_TEST_TRACE"; then
    printf 'Verification created a simulator below the deployment target.\n' >&2
    exit 1
fi
export RUNNER_ENVIRONMENT=github-hosted VERIFY_TEST_CASE=hosted-runtime
check_failure 74 'fixture UI test diagnostic' --apple-tests
grep -Fxq 'xcodebuild -downloadPlatform iOS -buildVersion 27.2 -architectureVariant arm64' "$VERIFY_TEST_TRACE"
test "$(grep -Fc 'xcrun simctl list -j runtimes available' "$VERIFY_TEST_TRACE")" = 2
grep -Fxq 'xcrun simctl delete 33333333-3333-3333-3333-333333333333' "$VERIFY_TEST_TRACE"
printf 'Verification failure propagation, simulator fallback, Apple phase and cleanup passed.\n'
