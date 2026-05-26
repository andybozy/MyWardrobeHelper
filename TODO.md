# TODO

## SEC-033 - Physical tag MCP tools and Codex tag workflows
Summary:
- Expose the existing physical-tag backend capabilities through the embedded MCP server so Codex can register, inspect, list, and resolve tags against live wardrobe state.
- Keep the tag tool behavior routed through the shared backend service layer already used by the API and web transports.
- Document the Codex-facing physical-tag workflow and current scope clearly.
Acceptance criteria:
- The MCP tool surface includes at least tag listing, tag fetch, tag registration, and tag resolution.
- The MCP tag tools call the shared backend service layer rather than duplicating repository logic.
- `docs/MCP.md`, `docs/CODEX_SETUP.md`, and `docs/TAGS.md` describe the tag tool workflow and current scope accurately.
- Backend tests cover the new MCP tag tools where practical.
- Rust formatting, clippy, tests, and an MCP smoke check pass.
Notes:
- Keep this section focused on tag MCP parity and operator workflow, not on NFC scanning itself or tag deletion.

## SEC-034 - Physical tag editing and deletion parity
Summary:
- Add a safe backend path for updating or removing physical tags after registration.
- Bring API, MCP, and docs into parity for the full physical-tag lifecycle.
Acceptance criteria:
- A user or Codex can update a tag's label, notes, or binding through the backend.
- A user or Codex can delete a physical tag cleanly.
- API and MCP docs describe the update/delete behavior and error cases.
- Tests cover the updated physical-tag lifecycle behavior.
Notes:
- Keep this section focused on the tag lifecycle itself, not scanner integrations.

## SEC-033 - Physical tag MCP tools and Codex tag workflows
Summary:
- Expose the current physical-tag backend capabilities through the embedded MCP server so Codex can register, inspect, list, and resolve tags against live wardrobe state.
- Keep the tag tool behavior routed through the existing shared service layer used by the API and web transports.
- Document the Codex-facing tag workflow and the intended operator usage.
Acceptance criteria:
- The MCP tool surface includes at least tag listing, tag fetch, tag registration, and tag resolution.
- The MCP tag tools call the shared backend service layer rather than duplicating repository logic.
- `docs/MCP.md`, `docs/CODEX_SETUP.md`, and `docs/TAGS.md` describe the tag tool workflow and current scope accurately.
- Backend tests cover the new MCP tag tools where practical.
- Rust formatting, clippy, tests, and an MCP smoke check pass.
Notes:
- Keep this section focused on tag MCP parity and operator workflow, not on NFC scanning itself or tag deletion.

## SEC-034 - Physical tag editing and deletion parity
Summary:
- Add a safe backend path for updating or removing physical tags after registration.
- Bring API, MCP, and docs into parity for the full physical-tag lifecycle.
Acceptance criteria:
- A user or Codex can update a tag's label, notes, or binding through the backend.
- A user or Codex can delete a physical tag cleanly.
- API and MCP docs describe the update/delete behavior and error cases.
- Tests cover the updated physical-tag lifecycle behavior.
Notes:
- Keep this section focused on the tag lifecycle itself, not scanner integrations.
