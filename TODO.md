# TODO

## SEC-029 - iOS item editing and backend PATCH flow
Summary:
- Add a native iOS edit-item flow that reuses the existing backend item model and `PATCH /api/v1/items/:id` contract.
- Let the app update richer lifecycle, condition, care, and usage-context metadata after item creation.
- Keep networking centralized and avoid duplicating item business rules in SwiftUI views.
Acceptance criteria:
- The iOS app can open an edit flow for an existing item and submit changes through the backend JSON API.
- The richer item metadata introduced in `SEC-024` can be updated from iOS where practical.
- The iOS docs describe the edit-item capability and any remaining limitations honestly.
- The documented iOS build validation path still passes.
Notes:
- Keep this section focused on item editing; do not turn it into a broader offline-sync or multi-screen redesign.
