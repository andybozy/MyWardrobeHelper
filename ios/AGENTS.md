# Apple client instructions

These instructions apply under `ios/` and supplement the repository root `AGENTS.md`.

- The shared SwiftUI app target `MyWardrobeHelperiOS` builds for iOS, iPadOS and native Apple silicon macOS. Use its shared app and contract scheme. The iOS UI tests have the separate `MyWardrobeHelperUITests` scheme.
- Keep backend data canonical. `UserDefaults` may store connection preferences and Keychain may store scoped credentials; neither may become a wardrobe source of truth.
- Keep one authenticated transport and session state shared by the feature view models. Do not create feature-local authentication rules.
- Contract changes to `Models/APIModels.swift` and `Networking/APIClient.swift` require the single API-contract owner and matching Rust/OpenAPI changes.
- Isolate platform differences such as device name, clipboard, loopback validation, transport labels, photo handling, sandbox entitlements, and lifecycle events behind minimal shared boundaries.
- Bind stored credentials to a normalized backend identity. Never log or display private keys, full session tokens, or pairing secrets.
- Do not add real NFC/QR scanning, macOS feature parity beyond the approved matrix, or offline authoritative persistence without an accepted task.
- Use `/tmp` DerivedData, disable signing for compile validation, and never alter or use the operator's signing credentials during audit work.

Discovery and lint:

```bash
xcodebuild -list -json \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
xcodebuild -showdestinations \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS
plutil -lint \
  ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.pbxproj
xmllint --noout \
  ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj/project.xcworkspace/contents.xcworkspacedata
```

iOS Debug and Release compile validation:

```bash
xcodebuild \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS \
  -configuration Debug \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath /tmp/MyWardrobeHelper-iOS-Debug \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
  build
xcodebuild \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS \
  -configuration Release \
  -destination 'generic/platform=iOS' \
  -derivedDataPath /tmp/MyWardrobeHelper-iOS-Release \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
  build
```

Native macOS validation:

```bash
xcodebuild \
  -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS \
  -configuration Debug \
  -destination 'generic/platform=macOS' \
  -derivedDataPath /tmp/MyWardrobeHelper-macOS-Debug \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
  build
```

Run the [shared contract tests](../TASKS.md#v-contract) on a discovered iOS simulator and native macOS. The [local verification guide](../docs/VERIFY_LOCAL.md) documents the iOS UI scheme and the unsigned app build matrix. Record the destination, Xcode version, exit status, and first failure.
