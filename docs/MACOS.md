# Apple companion support

The iPhone, iPad and native Mac clients share the `MyWardrobeHelperiOS` application target. The backend owns the wardrobe, validation, media and pairing records. Each client stores its connection preferences and device credentials locally.

| Platform | Minimum OS | Validation destination | Current status |
|---|---|---|---|
| iPhone and iPad (arm64) | iOS or iPadOS 26.5 | iOS Simulator Debug, generic iOS device Release | The app builds in both configurations. |
| Apple silicon Mac (arm64) | macOS 26.5 | Native macOS Debug and Release | The native app builds in both configurations. |

The companion supports connection profiles, pairing and session recovery, browsing and editing items, uploading and deleting media, backend photo analysis, manual ChatGPT suggestion import and manual tag lookup. The iOS app already implements these workflows. MAC-002 covers the same workflows in a native Mac window. Locations and trips remain available through the web UI. The release scope excludes visionOS, live scanning, Bonjour discovery and offline wardrobe storage.

## Shared code and platform behavior

- Both platforms use the same Foundation request and response models, networking, validation feedback, and SwiftUI connection, item and tag views. Contract tests compile the shared network and model sources independently of the app UI.
- `Models/APIModels.swift`, `Models/ServerProfile.swift`, `Networking/APIClient.swift`, `Networking/MediaUploadClient.swift`, `Services/`, `ContentView.swift` and the feature view models remain shared. The `ApplePlatform` adapter provides native device names, clipboard actions, toolbar placement, URL guidance and lifecycle behavior for the shared app.
- Photo selection uses Photos on both platforms. On Mac, **Choose Image File** also opens a file picker for JPEG or PNG images up to 20 MiB for Codex analysis. The server validates the selected photo. The shared lifecycle suspends the session heartbeat while the app is inactive. For item attachments, the Mac file picker accepts the same photos and videos as the iOS client. The client copies selected files while it has access and uploads the batch from a private temporary file.
- Use `http://127.0.0.1:8787` for a backend on the same Mac. For a server on another host, use its HTTPS URL and verify the CA fingerprint. Save the profile before testing it or entering the pairing code issued by the server operator.
- The project retains Swift 5 language mode and its existing minimum versions. Release validation currently targets Apple silicon. Adding another architecture or lowering a minimum OS needs a runtime and build check for that configuration.

## Verification

Run the [Xcode discovery commands](../AGENTS.md#required-baseline-commands) from the repository root. Compile the native app unsigned with the [Debug and Release commands](../EXECUTION_PLAN.md#unsigned-apple-builds). The shared scheme's native `test` action exercises loopback guidance, session lifecycle, transport labels and Mac file selection. The authenticated loopback workflow belongs to MAC-002. The [iOS guide](IOS.md#verification-note) covers simulator and device builds.
