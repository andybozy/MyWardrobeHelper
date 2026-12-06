# Apple companion support

The iPhone, iPad and native Mac clients share the `MyWardrobeHelperiOS` application target. The backend owns the wardrobe, validation, media and pairing records. Each client stores its connection preferences and device credentials locally.

| Platform | Minimum OS | Validation destination | Current status |
|---|---|---|---|
| iPhone and iPad (arm64) | iOS or iPadOS 26.5 | iOS Simulator Debug, generic iOS device Release | The app builds in both configurations. |
| Apple silicon Mac (arm64) | macOS 26.5 | Native macOS Debug and Release | The app build is tracked by MAC-001. |

The companion supports connection profiles, pairing and session recovery, browsing and editing items, uploading and deleting media, backend photo analysis, manual ChatGPT suggestion import and manual tag lookup. The iOS app already implements these workflows. MAC-002 covers the same workflows in a native Mac window. Locations and trips remain available through the web UI. The release scope excludes visionOS, live scanning, Bonjour discovery and offline wardrobe storage.

## Shared code and platform behavior

- Both platforms use the same Foundation request and response models, networking, validation feedback, and SwiftUI connection, item and tag views. Contract tests compile the shared network and model sources independently of the app UI.
- `Models/APIModels.swift`, `Models/ServerProfile.swift`, `Networking/APIClient.swift`, `Networking/MediaUploadClient.swift`, `Services/`, `ContentView.swift` and the feature view models remain shared. In `Features/Connection/ConnectionViewModel.swift` and `Features/Items/CreateItemView.swift`, isolate the UIKit and AppKit calls behind platform conditionals. Neither platform needs a separate app entry point.
- Device naming uses the platform device or host name. Clipboard actions use the iOS or Mac pasteboard. Photo and file selection, content types and scene lifecycle handling follow the capabilities of each platform.
- A Mac or an iOS simulator can reach a backend on the same Mac through loopback. A physical phone or tablet needs a reachable server address. The Mac app needs outgoing network access under its sandbox.
- The project retains Swift 5 language mode and its existing minimum versions. Release validation currently targets Apple silicon. Adding another architecture or lowering a minimum OS needs a runtime and build check for that configuration.

## Verification

Run the [Xcode discovery commands](../AGENTS.md#required-baseline-commands) from the repository root. Compile the native app unsigned with the [Debug and Release commands](../EXECUTION_PLAN.md#unsigned-apple-builds). The complete native app and its platform adapters are the MAC-001 gate. The [iOS guide](IOS.md#verification-note) covers simulator and device builds.
