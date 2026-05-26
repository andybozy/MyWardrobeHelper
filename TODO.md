# TODO

## SEC-026 - Post-implementation drift cleanup across docs, help text, and examples
Summary:
- Audit the repository for stale wording, outdated examples, and partially updated operator docs after recent item-metadata and workflow sections.
- Fix concrete drift between implemented behavior and the CLI help text, README-level docs, API examples, and iOS workspace notes.
- Refresh examples and guidance so future sections do not inherit misleading “basic”, “placeholder”, or pre-`SEC-024` payload descriptions.
Acceptance criteria:
- `src/cli.rs` help text no longer describes `export` as a placeholder flow and accurately explains the current `run`, `serve`, and `--lan` behavior.
- `docs/API.md` example payloads for `POST /api/v1/items/analyze-photo` and `POST /api/v1/items/import-suggestion` include the current suggestion fields such as `usage_contexts`, `condition_level`, `condition_issues`, `fit_notes`, and `alteration_notes`.
- The manual `MWH_ITEM_SUGGESTION_V1` examples used in docs and test fixtures are refreshed so they represent the current shared suggestion model instead of the older pre-`SEC-024` shape.
- `README.md`, `docs/README.md`, `docs/IOS.md`, and `ios/README.md` remove stale “basic item” or “placeholder” language where richer item creation and metadata flows already exist.
- `docs/README.md` and any other storage-layout docs that summarize `.data/` include the current `codex/` scratch directory when describing runtime-managed paths.
- The iOS-facing docs consistently describe the current create-item flow, including richer metadata entry, backend photo analysis, and the manual ChatGPT import path.
- Repository-level workflow docs clearly distinguish config defaults from command-specific runtime behavior so the default host, LAN-ready startup path, and MCP attach flow are not ambiguous.
- Documentation examples and support text are reviewed for drift against the current Rust domain model, OpenAPI contract, and iOS client models before the section is marked complete.
Notes:
- Concrete drift already identified includes stale CLI help for `export`, pre-`SEC-024` suggestion examples in `docs/API.md`, stale “basic item” wording in README/iOS docs, and an outdated placeholder summary in `ios/README.md`.
- Keep this section focused on truthfulness and operator clarity rather than broad content expansion.
