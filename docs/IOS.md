# iOS Companion App

## Current stage

The repository contains a native SwiftUI companion app at:

- `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj`

The current iOS app still talks to the backend over the ordinary local JSON API, but it now layers a stronger trusted-device pairing and keepalive session flow on top of that API. The broader connection architecture is documented in [CONNECTIONS.md](CONNECTIONS.md).

`SEC-038` is now in place:

- the connection screen can request a short-lived pairing code from the backend
- the user can complete pairing from iOS with a backend-issued certificate bundle
- the paired-device certificate, private key, and CA bundle are stored in Keychain
- the app can open a trusted-device session, keep it alive with heartbeats, and reconnect on foreground return
- the app can explicitly disconnect the current session or forget the paired device

`SEC-011` is now in place:

- a native SwiftUI project exists
- the app stores a backend server profile locally
- the app can test connectivity against `/api/v1/health` and `/api/v1/server-info`
- the backend is explicitly treated as the source of truth

`SEC-012` is now in place:

- the app can list items from the backend
- the app can open an item detail screen backed by `/api/v1/items/:id`
- the app can create item records through `/api/v1/items`

`SEC-024` is now in place:

- the app can create item records with richer lifecycle, acquisition, care, condition, fit, and usage-context metadata
- the item detail screen shows the backend-derived wear metrics and the richer lifecycle metadata fields

`SEC-029` is now in place:

- the item detail screen can open a native edit flow for an existing item
- the edit flow submits updates through `PATCH /api/v1/items/:id`
- richer lifecycle, care, condition, fit, and usage-context metadata can be updated from iOS

`SEC-044` is now in place:

- the create-item and edit-item flows now validate common field mistakes locally before submission
- invalid fields are shown inline in red with a short explanation
- the forms also show a red validation summary section when multiple fields need attention
- common backend validation failures are mapped back onto the relevant iOS fields where practical

`SEC-013` is now in place:

- the app can select images and videos from the photo library
- the app uploads media to `/api/v1/items/:id/media`
- the item detail screen refreshes backend media metadata after upload
- visible upload progress is shown while files are sent

`SEC-015` is now in place:

- the app has a `TagScannerService` abstraction
- the app includes a backend-backed tag resolution screen
- the scanner path is explicitly present but honestly reports that live scanning is not implemented yet

The Codex-backed photo-analysis slice is now partially in place:

- the create-item flow can analyze a selected photo through the backend
- the backend returns Codex-powered field suggestions
- the create sheet can prefill the item card before save

The manual personal-ChatGPT import path is now also in place:

- the create-item flow can copy the backend-owned reusable bootstrap prompt
- the bootstrap prompt is shown in a copy-ready text box inside the create-item flow
- the user can paste a ChatGPT `MWH_ITEM_SUGGESTION_V1` response into the app
- the backend validates and normalizes that pasted suggestion before the form is prefilled
- the bootstrap prompt box and the paste-response box are now visually distinct so the import target is explicit
- when the pasted response includes richer fields, the create-item form now prefills those richer lifecycle, acquisition, care, and repair-related sections before save

How to choose between the two item-suggestion paths:

- choose backend-side Codex analysis when you want the fewest taps and the backend machine already has a working local `codex` login
- choose the manual personal-ChatGPT path when you want to spend your own ChatGPT quota instead of backend-side Codex quota

## What the app does now

The current app focuses on local-network connection setup:

- edit a stored profile name
- edit a stored backend base URL
- save the profile in `UserDefaults`
- test the connection against the backend JSON API
- request a pairing approval from the backend
- complete trusted-device pairing from iOS
- store the paired-device bundle in Keychain
- maintain a trusted-device keepalive session with reconnect behavior
- show backend health counts and runtime details after a successful test
- browse the backend item list
- open item detail screens
- create item records from iOS
- edit existing item records from iOS
- delete item records from iOS
- create a richer item record with lifecycle, condition, care, acquisition, and usage-context metadata
- see inline red explanations for common item-form mistakes before the request is sent
- show inline create-status feedback when item creation is rejected or fails
- select one photo during item creation and let the backend prefill fields
- copy the reusable manual ChatGPT bootstrap prompt during item creation
- paste a manual ChatGPT response and prefill the same create-item fields
- upload one or more images/videos from the photo library to an item
- delete uploaded media from an item
- show uploaded media entries after success
- inspect richer lifecycle metadata and derived wear metrics on the item detail screen
- resolve backend tags manually from iOS
- expose a future scanner boundary without pretending NFC already works

The current Swift files are organized under:

- `Features/Connection/`
- `Features/Items/`
- `Networking/`
- `Models/`
- `Services/`

## Build and run

The project targets iPhone and iPad from version 26.5 and uses the same SwiftUI application target for native macOS. The [Apple support matrix](MACOS.md) records the required features, platform boundaries and validation destinations.

1. Open `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj` in Xcode.
2. Choose an iPhone simulator or a physical iPhone/iPad.
3. Build and run the app.

Backend startup for local testing:

```bash
cargo run --release
```

If you only need same-Mac simulator testing, `cargo run -- serve` is still enough.

## Base URL configuration

The [v1 connection contract](V1_CONTRACT.md#trust-and-sessions) defines server verification, origin-scoped storage, signed session opens and the re-pair flow for the security upgrade. IOS-002 owns the client implementation.

Recommended examples:

- Simulator on the same Mac as the backend:
  `http://127.0.0.1:8787`
- Physical iPhone/iPad on the same LAN:
  `http://192.168.x.x:8787`

The app does not assume `localhost` on device. Manual URL entry is the current expected path.

Important URL rules:

- `127.0.0.1` and `localhost` are only valid on the same Mac, typically in the iOS simulator.
- `0.0.0.0` is never a valid client URL for the app. It is only a backend bind address.
- On a physical iPhone or iPad, use the Mac's actual LAN URL such as `http://192.168.x.x:8787`.

## Local network and transport settings

The Xcode project now includes:

- `NSLocalNetworkUsageDescription`
- `NSAppTransportSecurity > NSAllowsLocalNetworking = YES`

That keeps the MVP focused on trusted local-network connectivity without introducing a cloud auth stack.

## Connection test behavior

The app runs:

- `GET /api/v1/health`
- `GET /api/v1/server-info`

Displayed information:

- health status
- item/location/trip counts
- backend version
- backend application name

The same screen also exposes:

- pairing-code request and code-entry controls
- paired-device status and certificate fingerprint
- current trusted-session heartbeat and expiry details
- explicit reconnect, disconnect, and forget-device actions

## Troubleshooting timeouts

If the app says the request timed out, check these first:

1. Make sure the backend is running in a LAN-accessible mode:
   `cargo run --release`
2. On a physical iPhone or iPad, do not use `127.0.0.1`, `localhost`, or `0.0.0.0`.
3. Use the Mac's printed LAN URL instead, such as `http://192.168.x.x:8787`.
4. Make sure the phone and the backend machine are on the same local network.
5. If the backend is running with `cargo run -- serve`, remember that this stays loopback-only unless you explicitly supply a LAN-capable host.

## Current limitations

- no tag-scanning integration yet
- no Bonjour discovery yet
- photo-based autocomplete depends on the backend machine having a working local `codex` CLI login
- the manual ChatGPT import path still requires an intentional copy/paste handoff; there is no direct ChatGPT app integration
- the trusted session currently rides on the normal local JSON API rather than full mutual TLS for every request

## Manual ChatGPT flow

The supported user flow is:

1. open the create-item sheet
2. tap `Copy Bootstrap Prompt`
3. paste that prompt into a personal ChatGPT chat once
4. upload one item photo there
5. copy the returned `MWH_ITEM_SUGGESTION_V1` JSON
6. paste it into the `Paste ChatGPT response` box, not the bootstrap prompt box
7. let the backend validate and prefill the item card

Import behavior notes:

- you can now paste the first fenced JSON block from a longer ChatGPT reply; the backend will extract it
- common paste artifacts such as smart double quotes are normalized automatically
- if the pasted content is still not strict JSON, the app now shows an explicit `Import failed:` message and keeps focus on the paste box

## Verification note

Run from the repository root. Discover the installed Xcode, SDKs and destinations before selecting a simulator for tests. An unsigned compile uses a generic destination and a fresh build directory.

```bash
xcodebuild -version
xcrun swiftc --version
xcrun simctl list devices available
(
  set -eu
  project=ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj
  xcodebuild -project "$project" -scheme MyWardrobeHelperiOS -showdestinations
  derived_data="$(mktemp -d /tmp/mywardrobehelper-ios.XXXXXX)"
  trap 'rm -r -- "$derived_data"' EXIT
  xcodebuild -project "$project" -scheme MyWardrobeHelperiOS -configuration Debug \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath "$derived_data" \
    CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO build
)
```

The [repository build instructions](../AGENTS.md#required-baseline-commands) also cover workspace discovery, project and XML validation, and compile-only Swift checking when the simulator SDK is installed. If full Xcode is installed outside the active developer directory, set `DEVELOPER_DIR` to its `Contents/Developer` directory for these commands.

The shared scheme also runs Foundation model and networking tests with a mocked URL session and the JSON fixtures under `tests/fixtures/contracts/`. Run the [two unsigned contract test commands](../TASKS.md#v-contract) on an installed iOS simulator and on native macOS.

## Next steps

- real NFC and/or QR scanning integration behind the existing scanner abstraction
