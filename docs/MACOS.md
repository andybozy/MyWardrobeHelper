# Apple companion support

The iPhone, iPad and native Mac clients share the `MyWardrobeHelperiOS` application target. The backend owns the wardrobe, validation, media and pairing records. Each client stores its connection preferences and device credentials locally.

| Platform | Minimum OS | Validation destination | Current status |
|---|---|---|---|
| iPhone and iPad (arm64) | iOS or iPadOS 26.5 | iOS Simulator Debug, generic iOS device Release | The app builds in both configurations. |
| Apple silicon Mac (arm64) | macOS 26.5 | Native macOS Debug and Release | The native app builds in both configurations. |

The companion supports connection profiles, pairing and session recovery, browsing and editing items, uploading and deleting media, backend photo analysis, manual ChatGPT suggestion import and manual tag lookup. The native Mac app presents these workflows in one wardrobe window. Locations and trips remain available through the web UI. The release scope excludes visionOS, live scanning, Bonjour discovery and offline wardrobe storage.

## Shared code and platform behavior

- Both platforms use the same Foundation request and response models, networking, validation feedback, and SwiftUI connection, item and tag views. Contract tests compile the shared network and model sources independently of the app UI.
- `Models/APIModels.swift`, `Models/ServerProfile.swift`, `Networking/APIClient.swift`, `Networking/MediaUploadClient.swift`, `Services/`, `ContentView.swift` and the feature view models remain shared. The `ApplePlatform` adapter provides native device names, clipboard actions, toolbar placement, URL guidance and lifecycle behavior for the shared app.
- Photo selection uses Photos on both platforms. On Mac, **Choose Image File** also opens a file picker for JPEG or PNG images up to 20 MiB for Codex analysis. The server validates the selected photo. The shared lifecycle suspends the session heartbeat while the app is inactive. For item attachments, the Mac file picker accepts the same photos and videos as the iOS client. The client copies selected files while it has access and uploads the batch from a private temporary file.
- Use `http://127.0.0.1:8787` for a backend on the same Mac. For a server on another host, use its HTTPS URL and verify the CA fingerprint. Save the profile before testing it or entering the pairing code issued by the server operator.
- The project retains Swift 5 language mode and its existing minimum versions. Release validation currently targets Apple silicon. Adding another architecture or lowering a minimum OS needs a runtime and build check for that configuration.

## Using the Mac companion

Use **Go → Connection**, **Go → Items** or **Go → Tags** to switch sections from the menu bar. The keyboard shortcuts are **⌘1**, **⌘2** and **⌘3**, respectively. The window supports the standard Mac close and resize behaviors.

- **Connection** saves and tests the selected origin. Enter the code issued by the server operator, then use the trusted session controls to refresh the lease, disconnect or reconnect. Forgetting the device removes the credential from the app. A local operator can revoke it on the backend. [Pairing and trust](CONNECTIONS.md)
- **Items** opens the backend list, item forms and media. Use **Choose Media Files** to select photos or videos from the Mac, or use the Photos picker. The Mac file pickers open in Documents. A caption entered before selection applies to the whole batch. The app shows byte progress during transfer and waits for the server to finish. Deleting a media record also removes its associated file through the backend.
- **Add Item** offers **Choose Image File** for JPEG/PNG photo analysis. **Copy Bootstrap Prompt** copies the manual suggestion prompt to the Mac clipboard. Paste the resulting JSON, import it, and review the fields before creating the wardrobe item. [Suggestion workflows](IOS.md#manual-chatgpt-flow)
- **Tags** looks up one registered tag in the backend. Choose its type, enter its identifier, and press Return or select **Resolve from Backend**.

The app displays as **MyWardrobeHelper** and uses the existing bundle identifier for upgrades. [Apple product configuration and release checks](APPLE_RELEASE.md)

## Verification

Run the [Xcode discovery commands](../AGENTS.md#required-baseline-commands) from the repository root. Compile the native app unsigned with the [Debug and Release commands](../EXECUTION_PLAN.md#unsigned-apple-builds). Run the focused window, command and clipboard tests with the following command. The rest of the same suite covers profile/session behavior and file import. The [iOS guide](IOS.md#verification-note) covers simulator and device builds.

```bash
wardrobe_macos_derived="$(mktemp -d /tmp/mywardrobehelper-macos-tests.XXXXXX)"
xcodebuild -project ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj \
  -scheme MyWardrobeHelperiOS -configuration Debug -destination 'platform=macOS,arch=arm64' \
  -derivedDataPath "$wardrobe_macos_derived" CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO \
  -parallel-testing-enabled NO -only-testing:MyWardrobeHelperContractTests/MacCompanionTests test
```

Use a new temporary data directory for a manual Mac check. Start the server on loopback and use the exact URL it prints for the app. Issue the one-time operator credential from a second terminal using the same directory. [Operator sign-in](CONNECTIONS.md#local-operator-sign-in)

```bash
wardrobe_mac_smoke="$(mktemp -d /tmp/mywardrobehelper-mac.XXXXXX)"
cargo run --locked --release -- --data-dir "$wardrobe_mac_smoke" init
cargo run --locked --release -- --data-dir "$wardrobe_mac_smoke" --host 127.0.0.1 --port 18787 serve
```

1. On the Mac, confirm the wardrobe window resizes and open each section with its **Go** shortcut. Save the loopback origin and test health. Sign in as the local operator and issue an approval. Pair, refresh, disconnect and reconnect with the companion.
2. Create and edit a synthetic item, reopen it from the list, and verify the saved edit. Add a synthetic PNG and MP4 together with a caption. Check the listing, delete one attachment, and reopen the item.
3. Run backend analysis with a local stub for Codex during automated verification. Try the manual bootstrap with a synthetic suggestion and review the imported fields before saving.
4. Register a test tag locally through the operator UI or MCP. Use the Mac Tags section to resolve it. Delete the test item and verify it is absent from the backend list.
