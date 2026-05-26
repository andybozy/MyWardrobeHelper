# iOS Workspace Notes

The native iOS companion app lives under `ios/MyWardrobeHelperiOS/`.

Current state:

- Xcode project exists as a native SwiftUI app with connection, item, media-upload, and tag-resolution flows
- richer item metadata creation and detail display are now in place through `SEC-024`
- native item editing through the backend `PATCH` flow is now in place through `SEC-029`

The Rust backend remains the source of truth. The iOS app will only talk to the backend JSON API.
