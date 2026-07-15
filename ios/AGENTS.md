# Apple client instructions

These instructions apply under `ios/` and supplement the repository root `AGENTS.md`.

- There is currently one shared SwiftUI app target named `MyWardrobeHelperiOS`. iOS builds; native macOS is declared but currently fails. Do not assume separate targets or schemes.
- Keep backend data canonical. `UserDefaults` may store connection preferences and Keychain may store scoped credentials; neither may become a wardrobe source of truth.
- Keep one authenticated transport/session state shared by feature view models once the contract milestone defines it. Do not create feature-local authentication rules.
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

Native macOS validation, required only after the macOS support task is active:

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

The scheme has no test action at the audit baseline. Once test targets are added, run `xcodebuild test` on a discovered iOS simulator and on macOS for every claimed shared behavior. Record the exact destination, Xcode version, exit status, and first failure.
