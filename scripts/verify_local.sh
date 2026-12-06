#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
project='ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj'
scheme='MyWardrobeHelperiOS'

apple_tests_only=false
case "${1:-}" in
    '') [[ "$#" -eq 0 ]] || exit 2 ;;
    --apple-tests)
        [[ "$#" -eq 1 ]] || exit 2
        apple_tests_only=true
        ;;
    *)
        printf 'Usage: %s [--apple-tests]\n' "$0" >&2
        exit 2
        ;;
esac

run() {
    local status
    printf '+ ' >&2
    printf '%q ' "$@" >&2
    printf '\n' >&2
    if "$@"; then
        return 0
    else
        status=$?
        printf 'Verification stopped (exit %s) at %s.\n' "$status" "$1" >&2
        return "$status"
    fi
}

verification_root="$(mktemp -d "${TMPDIR:-/tmp}/mywardrobehelper-verify.XXXXXX")"
verification_simulator=''
cleanup() {
    local status=$? cleanup_status=0
    trap - EXIT
    if [[ -n "$verification_simulator" ]]; then
        run xcrun simctl delete "$verification_simulator" || cleanup_status=$?
    fi
    run rm -r -- "$verification_root" || cleanup_status=$?
    if [[ "$status" -eq 0 ]]; then
        status=$cleanup_status
    fi
    if [[ "$status" -eq 0 ]]; then
        printf 'Local verification passed.\n'
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
while IFS= read -r setting; do
    unset "$setting"
done < <(compgen -v MYWARDROBEHELPER_)

if [[ "$apple_tests_only" == false ]]; then
    mkdir "$verification_root/bin" "$verification_root/rust"

    # The doctor's optional Codex readiness probe must never invoke the user's CLI.
    printf '#!/bin/sh\nexit 1\n' > "$verification_root/bin/codex"
    chmod +x "$verification_root/bin/codex"
    export PATH="$verification_root/bin:$PATH"
    export CARGO_NET_OFFLINE=true
    export RUSTUP_AUTO_INSTALL=0
    run cargo fmt --all -- --check
    run cargo clippy --locked --all-targets --all-features -- -D warnings
    run env TMPDIR="$verification_root/rust" cargo test --locked --all-features
    run cargo build --locked --release --all-features
    run cargo run --locked -- help

    cli=(cargo run --locked -- --data-dir "$verification_root/data" --host 127.0.0.1)
    run "${cli[@]}" init
    run "${cli[@]}" doctor
    run "${cli[@]}" backup
    run "${cli[@]}" export
    run "${cli[@]}" logs recent

    run jq empty openapi/openapi.json
fi
run plutil -lint "$project/project.pbxproj"
run xmllint --noout "$project/project.xcworkspace/contents.xcworkspacedata" \
    "$project/xcshareddata/xcschemes/$scheme.xcscheme"

xcode=(xcodebuild -project "$project" -scheme "$scheme" -disableAutomaticPackageResolution -skipPackageUpdates)
destinations="$(run "${xcode[@]}" -showdestinations)"
simulator_ids() {
    awk '
        /Destinations incompatible with/ { exit }
        /platform:iOS Simulator,/ && match($0, /id:[[:xdigit:]-]+/) {
            print substr($0, RSTART + 3, RLENGTH - 3)
        }
    '
}
compatible_ios_runtimes() {
    run xcrun simctl list -j runtimes available | jq -ce --arg minimum "$1" '
        def version: split(".") + ["0", "0"] | .[:3] | map(tonumber);
        ($minimum | version) as $min
        | [ .runtimes[]
          | select(.isAvailable and (.identifier | startswith("com.apple.CoreSimulator.SimRuntime.iOS-")))
          | select((.supportedArchitectures // ["arm64"]) | index("arm64"))
          | select((.version | version) >= $min) ]
    '
}
compatible_simulators="$(simulator_ids <<< "$destinations")"
if ! awk '
    /Destinations incompatible with/ { exit }
    /platform:macOS, arch:arm64,/ { found = 1 }
    END { exit !found }
' <<< "$destinations"; then
    printf 'The scheme requires a compatible native arm64 macOS destination.\n' >&2
    exit 1
fi

devices="$(run xcrun simctl list -j devices available)"
runtime_fallback=false
# Match Xcode's compatible devices to Core Simulator metadata and prefer newer iOS runtimes.
selection="$(jq -er --arg ids "$compatible_simulators" '
    [ .devices | to_entries[]
      | .key as $runtime
      | select($runtime | startswith("com.apple.CoreSimulator.SimRuntime.iOS-"))
      | .value[]
      | select(.isAvailable and .deviceTypeIdentifier and (.udid as $id | $ids | split("\n") | index($id)))
      | { runtime: $runtime, type: .deviceTypeIdentifier,
          version: ($runtime | split("iOS-")[1] | split("-") | map(tonumber)) } ]
    | sort_by([.version, (.type | contains(".iPhone-")), (.type | endswith(".iPhone-18-Pro")), .type])
    | last | select(. != null) | [.type, .runtime] | @tsv
' <<< "$devices")" || {
    runtime_fallback=true
    # A runner may have runtimes installed before any devices have been created.
    settings="$(run "${xcode[@]}" -configuration Debug -destination 'generic/platform=iOS Simulator' -showBuildSettings -json)"
    minimum="$(jq -er --arg target "$scheme" '
        .[] | select(.target == $target) | .buildSettings.IPHONEOS_DEPLOYMENT_TARGET
        | select(type == "string" and test("^[0-9]+(\\.[0-9]+){0,2}$"))
    ' <<< "$settings")"
    runtimes="$(compatible_ios_runtimes "$minimum")"
    if [[ "$runtimes" == '[]' && "${MWH_CI_INSTALL_IOS_RUNTIME:-}" == true &&
        "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted ]]; then
        sdk_version="$(run xcrun --sdk iphonesimulator --show-sdk-version)"
        run xcodebuild -downloadPlatform iOS -buildVersion "$sdk_version" -architectureVariant arm64
        runtimes="$(compatible_ios_runtimes "$minimum")"
    fi
    run xcrun simctl list -j devicetypes > "$verification_root/device-types.json"
    selection="$(jq -er --slurpfile types "$verification_root/device-types.json" '
        def version: split(".") + ["0", "0"] | .[:3] | map(tonumber);
        [ .[]
          | .identifier as $runtime
          | (.version | version) as $version
          | (.supportedDeviceTypes // []) as $supported
          | (if ($supported | length) > 0 then $supported[]
             else $types[0].devicetypes[]
             | select((.minRuntimeVersionString // "0" | version) <= $version
                      and (.maxRuntimeVersionString // "65535.255.255" | version) >= $version)
             end)
          | select(.productFamily == "iPhone" or .productFamily == "iPad")
          | { runtime: $runtime, type: .identifier, version: $version, family: .productFamily } ]
        | sort_by([.version, (.family == "iPhone"), (.type | endswith(".iPhone-18-Pro")), .type])
        | last | select(. != null) | [.type, .runtime] | @tsv
    ' <<< "$runtimes")" || {
        printf 'No compatible iOS simulator runtime at deployment target %s or later. Install one in Xcode.\n' "$minimum" >&2
        exit 1
    }
}

IFS=$'\t' read -r device_type runtime <<< "$selection"
simulator_id="$(run xcrun simctl create "${verification_root##*/}" "$device_type" "$runtime")"
if [[ ! "$simulator_id" =~ ^[[:xdigit:]]{8}(-[[:xdigit:]]{4}){3}-[[:xdigit:]]{12}$ ]]; then
    printf 'Core Simulator did not return a valid ID for the new test device.\n' >&2
    exit 1
fi
verification_simulator="$simulator_id"
if [[ "$runtime_fallback" == true ]]; then
    destinations="$(run "${xcode[@]}" -showdestinations)"
    compatible_simulators="$(simulator_ids <<< "$destinations")"
    if [[ $'\n'"$compatible_simulators"$'\n' != *$'\n'"$verification_simulator"$'\n'* ]]; then
        printf 'Xcode does not list the new simulator as a compatible destination.\n' >&2
        exit 1
    fi
fi

unsigned=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO)
if [[ "$apple_tests_only" == false ]]; then
    run "${xcode[@]}" -configuration Debug -destination 'generic/platform=iOS Simulator' \
        -derivedDataPath "$verification_root/ios-debug" "${unsigned[@]}" build
    run "${xcode[@]}" -configuration Release -destination 'generic/platform=iOS' \
        -derivedDataPath "$verification_root/ios-release" "${unsigned[@]}" build
fi
run "${xcode[@]}" -configuration Debug -destination 'platform=macOS,arch=arm64' \
    -derivedDataPath "$verification_root/mac-tests" "${unsigned[@]}" -parallel-testing-enabled NO test
run "${xcode[@]}" -configuration Debug -destination "platform=iOS Simulator,id=$verification_simulator" \
    -derivedDataPath "$verification_root/ios-tests" "${unsigned[@]}" -parallel-testing-enabled NO test
run xcodebuild -project "$project" -scheme MyWardrobeHelperUITests \
    -disableAutomaticPackageResolution -skipPackageUpdates -configuration Debug \
    -destination "platform=iOS Simulator,id=$verification_simulator" \
    -derivedDataPath "$verification_root/ios-ui-tests" "${unsigned[@]}" -parallel-testing-enabled NO test
