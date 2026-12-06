# iOS Companion App

## Current stage

The repository contains a native SwiftUI companion app at:

- `ios/MyWardrobeHelperiOS/MyWardrobeHelperiOS/MyWardrobeHelperiOS.xcodeproj`

The SwiftUI companion connects to the canonical Rust backend. The app verifies the LAN server's TLS identity, pairs with a local operator code and authenticates wardrobe requests with an expiring device session. See the [connection contract](V1_CONTRACT.md#trust-and-sessions) for details.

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
- the edit flow sends changed fields through `PATCH /api/v1/items/:id`. Erase an optional value to clear it. Erase a list to save an empty list. Saving an unrelated edit preserves the item's location and its other metadata.
- richer lifecycle, care, condition, fit, and usage-context metadata can be updated from iOS

`SEC-044` is now in place:

- the create-item and edit-item flows now validate common field mistakes locally before submission
- invalid fields are shown inline in red with a short explanation
- the forms also show a red validation summary section when multiple fields need attention
- common backend validation failures are mapped back onto the relevant iOS fields where practical

`SEC-013` is now in place:

- select up to eight photos or videos for one item and optionally add a shared caption
- JPEG, PNG, HEIC and HEIF images can be up to 20 MiB each. MP4 and MOV videos can be up to 128 MiB each. The combined files can be up to 256 MiB.
- the app stages each selected file in private temporary storage and reports failures against its filename or selection number
- a selection with any rejected file stays local. Choose the supported files again to send them as one atomic batch. Every accepted file appears in the item’s media when the backend confirms the upload.
- preparation, bytes sent and server processing have separate status. Cancel Upload releases the temporary files. If the connection drops or cancellation occurs after handoff to the network, use Reload Media to check the backend before retrying.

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
- enter a pairing approval issued by the local operator
- complete trusted-device pairing from iOS
- store the paired-device bundle in Keychain under the saved server origin and its CA fingerprint
- maintain a trusted-device keepalive session with reconnect behavior
- show public health and load wardrobe counts after connecting a paired device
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

Backend setup and operator access are described in [Connections](CONNECTIONS.md). Sign in to the local browser with a credential from `operator login`, then open **Pair a device** to issue the short-lived approval. The [operator API](API.md#implemented-endpoints) also supports issuing approvals.

## Base URL configuration

Enter only the scheme, host and optional port in Connection. For example, enter `https://wardrobe.local:8789` when the Mac's server certificate covers that name, or use its LAN IP when the certificate covers that address. A physical iPhone or iPad requires HTTPS and a reachable LAN address. The simulator and native Mac may also use a configured same-Mac loopback API.

For HTTPS, ask the operator for the server CA's SHA-256 fingerprint and enter it before saving. Save verifies trust for a changed origin or fingerprint. The app compares the public CA in the presented chain against the fingerprint and verifies the server name, expiry and chain. It sends secrets only after that verification. If the issuing CA changes, confirm the new fingerprint with the operator and pair again.

Saving a new profile selects that origin and fingerprint. The app can reuse an existing credential when you reselect its original profile. Older unscoped credentials require a fresh pairing code. The app keeps the legacy record until the replacement has been saved and read back for its selected profile. Keychain stores device credentials. The app keeps session tokens in memory.

## Local network and transport settings

The Xcode project now includes:

- `NSLocalNetworkUsageDescription`
- `NSAppTransportSecurity > NSAllowsLocalNetworking = YES`

That keeps the MVP focused on trusted local-network connectivity without introducing a cloud auth stack.

## Photos and privacy

Item details and notes, tag data, and the trusted-device name and identifier used for pairing are sent to the backend configured in Connection for wardrobe and pairing features. Item records and photos or videos you attach are stored there. Photo analysis is optional: the selected image goes to that backend, and its operator controls whether the backend invokes its configured Codex CLI for suggestions. Ask the operator which analysis configuration is active and review its applicable service terms; this app does not set or characterize any provider's data-handling practices. The separate manual ChatGPT path is user-directed: you choose whether to upload a photo to your personal ChatGPT chat. The app stores its connection preferences in app-only `UserDefaults`, declared under Apple's [required-reason API rules](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitype); the [privacy manifest data categories](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacycollecteddatatypes) describe the app data involved.

## Connection and session recovery

Test Connection reads public health. A paired Apple client can also read authenticated server info. Enter a pairing code from the local operator, complete pairing and connect. The session renews every 30 seconds in the foreground.

When the connection drops, the app waits 1, 2, 4 and 8 seconds between reconnect attempts. If the attempts fail, reconnect manually. When a closed or expired lease is reported, the app can obtain one fresh lease. Revocation and pairing-required errors stop recovery. The app shows trust errors separately and retains the saved profile. Once you verify the server again with Test Connection, reconnect from Connection.

Disconnect closes the active session. Forget Device removes the saved credential for this profile from the app. The local operator can revoke a device to invalidate its server-side enrollment and sessions. Submit a failed item edit or upload again after restoring the session.

## Items and navigation

Open **Items** after saving a connection. A saved item appears in the list. Editing or deleting it updates the same list when you return from its detail screen. The detail screen loads item data and media separately, so a failed media request leaves the item available. Changing the saved server or navigating away discards stale results from the earlier request.

The shared contract scheme tests this behavior with an injected API. The iOS simulator scheme `MyWardrobeHelperUITests` exercises creation, editing, deletion, oversized and unsupported selections, and cancellation with a temporary synthetic wardrobe. Both run through the local verification script. [Local verification](VERIFY_LOCAL.md)

## Current limitations

- no tag-scanning integration yet
- no Bonjour discovery yet
- photo-based autocomplete depends on the backend machine having a working local `codex` CLI login
- the manual ChatGPT import path still requires an intentional copy/paste handoff; there is no direct ChatGPT app integration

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
