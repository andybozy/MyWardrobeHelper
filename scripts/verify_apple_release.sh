#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "$0")/.."
project='ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj'
scheme='MyWardrobeHelperiOS'
xcode=(xcodebuild -project "$project" -scheme "$scheme" -disableAutomaticPackageResolution -skipPackageUpdates)
unsigned=(CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM=)
adhoc=(CODE_SIGNING_ALLOWED=YES CODE_SIGNING_REQUIRED=YES CODE_SIGN_IDENTITY=-
       AD_HOC_CODE_SIGNING_ALLOWED=YES CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM=
       PROVISIONING_PROFILE= PROVISIONING_PROFILE_SPECIFIER=)

run() {
    printf '+ ' >&2
    printf '%q ' "$@" >&2
    printf '\n' >&2
    "$@"
}

scratch="$(mktemp -d "${TMPDIR:-/tmp}/mywardrobehelper-apple-release.XXXXXX")"
cleanup() {
    local status=$? cleanup_status=0
    run rm -r -- "$scratch" || cleanup_status=$?
    if [[ "$status" -eq 0 ]]; then
        status=$cleanup_status
    fi
    if [[ "$status" -eq 0 ]]; then
        printf 'Apple release artifact verification passed.\n'
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
shopt -s nullglob

verify_product() {
    local app="$1" platform="$2" label="$3" resources plist
    if [[ "$platform" == macos ]]; then
        resources="$app/Contents/Resources"
        plist="$app/Contents/Info.plist"
    else
        resources="$app"
        plist="$app/Info.plist"
    fi
    local assets="$resources/Assets.car" privacy="$resources/PrivacyInfo.xcprivacy"
    run plutil -lint "$plist" "$privacy"
    run xcrun assetutil --info "$assets" > "$scratch/asset-info.json"
    run python3 - "$plist" "$privacy" "$scratch/asset-info.json" "$platform" "$label" <<'PY'
import json
from pathlib import Path
import plistlib
import sys

info_path, privacy_path, assets_path = map(Path, sys.argv[1:4])
platform, label = sys.argv[4:6]

def check(condition, message):
    if not condition:
        sys.exit(f"{label}: {message}")

with info_path.open("rb") as file:
    info = plistlib.load(file)
with privacy_path.open("rb") as file:
    privacy = plistlib.load(file)
with assets_path.open() as file:
    assets = json.load(file)

check(info.get("CFBundleIdentifier") == "com.andybozy.MyWardrobeHelperiOS", "unexpected bundle identifier")
check(info.get("CFBundleDisplayName") == "MyWardrobeHelper", "unexpected CFBundleDisplayName")
ats = info.get("NSAppTransportSecurity", {})
check(ats.get("NSAllowsLocalNetworking") is True
      and set(ats) == {"NSAllowsLocalNetworking"}, "ATS must contain only the local networking allowance")
usage = info.get("NSLocalNetworkUsageDescription")
check(isinstance(usage, str) and bool(usage.strip()), "local network purpose string missing")
check("NFCReaderUsageDescription" not in info, "NFC purpose string is present")
check(privacy.get("NSPrivacyTracking") is False and privacy.get("NSPrivacyTrackingDomains") == [],
      "privacy manifest must disable tracking with no tracking domains")
check(privacy.get("NSPrivacyAccessedAPITypes") == [{
    "NSPrivacyAccessedAPIType": "NSPrivacyAccessedAPICategoryUserDefaults",
    "NSPrivacyAccessedAPITypeReasons": ["CA92.1"],
}], "privacy manifest must declare only UserDefaults reason CA92.1")
declared = privacy.get("NSPrivacyCollectedDataTypes", [])
categories = {
    "NSPrivacyCollectedDataTypeOtherUserContent",
    "NSPrivacyCollectedDataTypePhotosorVideos",
    "NSPrivacyCollectedDataTypeDeviceID",
    "NSPrivacyCollectedDataTypeName",
}
check(len(declared) == len(categories)
      and {entry.get("NSPrivacyCollectedDataType") for entry in declared} == categories,
      "privacy manifest collection categories differ from the documented scope")
check(all(entry.get("NSPrivacyCollectedDataTypeLinked") is True
          and entry.get("NSPrivacyCollectedDataTypeTracking") is False
          and entry.get("NSPrivacyCollectedDataTypePurposes") == ["NSPrivacyCollectedDataTypePurposeAppFunctionality"]
          for entry in declared), "privacy manifest collection purposes differ from the documented scope")
check(any(e.get("Name") == "AppIcon" for e in assets), "AppIcon missing from the asset catalog")

if platform == "macos":
    icon = info.get("CFBundleIconFile")
    check(icon in ("AppIcon", "AppIcon.icns"), "Mac icon is not linked in Info.plist")
    path = info_path.parent / "Resources" / "AppIcon.icns"
    check(path.is_file() and path.stat().st_size > 8, "compiled Mac AppIcon.icns is missing")
    with path.open("rb") as file:
        check(file.read(4) == b"icns", "compiled Mac AppIcon.icns has an invalid header")
else:
    for key in ("CFBundleIcons", "CFBundleIcons~ipad"):
        primary = info.get(key, {}).get("CFBundlePrimaryIcon", {})
        check(primary.get("CFBundleIconName") == "AppIcon", f"{key} does not name AppIcon")

print(f"{label}: bundle ID, display name, ATS, local network purpose, icons and privacy manifest passed")
PY
}

verify_mac_entitlements() {
    local app="$1" label="$2"
    run codesign --verify --strict "$app"
    # Capture signing metadata rather than printing it. The build is ad hoc.
    codesign -dvv "$app" >"$scratch/signing.txt" 2>&1
    if ! grep -Fxq 'Signature=adhoc' "$scratch/signing.txt"; then
        printf '%s: expected an ad-hoc signature.\n' "$label" >&2
        return 1
    fi
    run codesign -d --entitlements :- "$app" >"$scratch/entitlements.plist"
    run plutil -lint "$scratch/entitlements.plist"
    run python3 - "$scratch/entitlements.plist" "$label" <<'PY'
import plistlib
import sys

with open(sys.argv[1], "rb") as file:
    entitlements = plistlib.load(file)
label = sys.argv[2]
required = {
    "com.apple.security.app-sandbox",
    "com.apple.security.network.client",
    "com.apple.security.files.user-selected.read-only",
}
for key in sorted(required):
    if entitlements.get(key) is not True:
        sys.exit(f"{label}: missing {key}")
for key in ("com.apple.security.network.server", "com.apple.security.files.user-selected.read-write",
            "com.apple.developer.nfc.readersession.formats", "com.apple.developer.team-identifier"):
    if entitlements.get(key):
        sys.exit(f"{label}: unexpected {key}")
print(f"{label}: ad-hoc effective sandbox, outgoing networking and read-only file selection passed")
PY
}

build_and_verify() {
    local label="$1" platform="$2" configuration="$3" destination="$4" product_dir="$5"
    local derived="$scratch/$label"
    local options=(-configuration "$configuration" -destination "$destination" -derivedDataPath "$derived")
    run "${xcode[@]}" "${options[@]}" "${unsigned[@]}" build
    local apps=("$derived/Build/Products/$product_dir"/*.app)
    if [[ "${#apps[@]}" -ne 1 ]]; then
        printf '%s: expected exactly one built application.\n' "$label" >&2
        return 1
    fi
    verify_product "${apps[0]}" "$platform" "$label"
    if [[ "$platform" == macos ]]; then
        run "${xcode[@]}" "${options[@]}" "${adhoc[@]}" build
        verify_mac_entitlements "${apps[0]}" "$label"
    fi
}

build_and_verify ios-simulator-debug ios Debug 'generic/platform=iOS Simulator' Debug-iphonesimulator
build_and_verify ios-device-release ios Release 'generic/platform=iOS' Release-iphoneos
build_and_verify macos-debug macos Debug 'platform=macOS,arch=arm64' Debug
build_and_verify macos-release macos Release 'platform=macOS,arch=arm64' Release
