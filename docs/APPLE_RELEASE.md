# Apple release readiness

The shared `MyWardrobeHelperiOS` target supports iPhone and iPad on iOS or iPadOS 26.5 or later, and native Apple silicon Mac on macOS 26.5 or later. The validation matrix uses Xcode 27.2 and covers an iOS Simulator Debug build, a generic iOS device Release build, and native macOS Debug and Release builds.

The display name is **MyWardrobeHelper**. The app product, bundle name and executable keep the `MyWardrobeHelperiOS` name, and the installed bundle identifier remains `com.andybozy.MyWardrobeHelperiOS` so updates use the existing app identity. Both platforms share the Swift sources, version settings and AppIcon catalog.

## Build and run

Open `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj`, select the **MyWardrobeHelperiOS** scheme, then choose your Mac or an iOS simulator. The unsigned checks run without an Apple developer team. To run on a physical iPhone or iPad, choose your own signing team locally in Xcode and follow the device's development setup. Keep local signing choices out of version control. [Running your app on a device](https://developer.apple.com/documentation/xcode/running-your-app-on-simulated-or-physical-devices)

Use the backend's loopback URL on the Mac or simulator and the verified HTTPS URL on a physical device. `AppInfo.plist` supplies the nested ATS capability for local networking and the network and photo usage descriptions in both configurations. The app's transport verifies the certificate chain, server identity and pinned CA for HTTPS. The Mac sandbox allows outgoing client connections and read-only access to user-selected files. [Connection setup](CONNECTIONS.md) · [Local network ATS setting](https://developer.apple.com/documentation/bundleresources/information-property-list/nsapptransportsecurity/nsallowslocalnetworking) · [Mac sandbox entitlements](https://developer.apple.com/documentation/xcode/configuring-the-macos-app-sandbox)

## Verify built products

From the repository root, run the release verifier. It builds unsigned products in fresh temporary DerivedData, checks the built property lists, app icons and privacy manifest, and inspects entitlements on a disposable ad-hoc macOS product.

```bash
scripts/verify_apple_release.sh
```

To inspect an unsigned macOS product by hand, use a temporary build directory and read the plist from the app bundle.

```bash
(
  set -euo pipefail
  wardrobe_apple_build="$(mktemp -d /tmp/mywardrobehelper-apple-build.XXXXXX)"
  trap 'rm -rf "$wardrobe_apple_build"' EXIT
  wardrobe_apple_project=ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
  xcodebuild -project "$wardrobe_apple_project" -scheme MyWardrobeHelperiOS \
    -configuration Release -destination 'generic/platform=macOS' \
    -derivedDataPath "$wardrobe_apple_build" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
  wardrobe_apple_app="$wardrobe_apple_build/Build/Products/Release/MyWardrobeHelperiOS.app"
  plutil -lint "$wardrobe_apple_app/Contents/Info.plist" \
    "$wardrobe_apple_app/Contents/Resources/PrivacyInfo.xcprivacy"
  plutil -extract NSAppTransportSecurity xml1 -o - "$wardrobe_apple_app/Contents/Info.plist"
)
```

The expected Mac entitlements are `com.apple.security.app-sandbox`, `com.apple.security.network.client` and `com.apple.security.files.user-selected.read-only`. The release verifier checks the signed form with `codesign -d --entitlements :-`. An unsigned product permits bundle inspection while the ad-hoc product permits entitlement inspection.

## Privacy checklist

- The app stores the selected server profile in `UserDefaults` for its own use. The privacy manifest declares reason `CA92.1` for that access. Paired device credentials are held by the platform Keychain and scoped to the verified backend.
- The configured backend retains item details, notes, tags, and any photos or videos selected for item attachments. Pairing records the editable device name and a backend-issued device identifier. The manifest declares these data categories as linked for app functionality, with tracking disabled. The backend operator can enable the separate Codex photo-analysis path. [Privacy notes](IOS.md#photos-and-privacy) · [Apple required-reason APIs](https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api)
- Test the network description on a fresh install when verifying a physically connected device. The native file picker grants access to the selected files while the app copies them to upload staging.

## Optional local archive inspection

The following commands create temporary unsigned archives for local inspection. They are separate from the release verifier. Distribution requires the operator's own signing and provisioning setup.

```bash
(
  set -euo pipefail
  wardrobe_apple_archive="$(mktemp -d /tmp/mywardrobehelper-apple-archive.XXXXXX)"
  trap 'rm -rf "$wardrobe_apple_archive"' EXIT
  wardrobe_apple_project=ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
  xcodebuild -project "$wardrobe_apple_project" -scheme MyWardrobeHelperiOS \
    -configuration Release -destination 'generic/platform=iOS' \
    -derivedDataPath "$wardrobe_apple_archive/ios-build" \
    -archivePath "$wardrobe_apple_archive/iOS.xcarchive" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO archive
  xcodebuild -project "$wardrobe_apple_project" -scheme MyWardrobeHelperiOS \
    -configuration Release -destination 'generic/platform=macOS' \
    -derivedDataPath "$wardrobe_apple_archive/mac-build" \
    -archivePath "$wardrobe_apple_archive/macOS.xcarchive" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO archive
  plutil -lint "$wardrobe_apple_archive/iOS.xcarchive/Info.plist" \
    "$wardrobe_apple_archive/macOS.xcarchive/Info.plist"
)
```
