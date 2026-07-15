# Rust server instructions

These instructions apply under `src/` and supplement the repository root `AGENTS.md`.

- `services/mod.rs` owns validation, normalization, authorization policy, and cross-repository business behavior.
- `repositories/sqlite.rs` owns SQL and transaction boundaries. Check `rows_affected()` for targeted mutations and return a typed not-found/conflict outcome instead of a false success.
- `api/mod.rs`, `web/mod.rs`, and `mcp/mod.rs` are transport adapters. Keep domain behavior out of handlers.
- `domain/mod.rs`, API DTOs, MCP schemas, `openapi/openapi.json`, and Apple models form a shared contract. Use a single contract owner for changes spanning them.
- Never change an existing migration file. Add a new numbered migration, test both fresh initialization and upgrade from the previous schema, and document rollback/restore behavior.
- Do not expose filesystem paths, certificate material, pairing codes, or session state from LAN endpoints unless the active contract explicitly requires it.
- Keep HTTP smoke tests loopback-only and use a fresh `/tmp` data directory.
- Add focused service tests first, then transport tests for status code and error-envelope behavior.

Required verification for server changes:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo build --release --all-features
```

For migration changes also run the exact throwaway-data sequence from root `AGENTS.md` (`init`, `doctor`, and the task-specific upgrade fixture). For API/MCP changes validate `jq empty openapi/openapi.json` and the documented MCP initialization/tool calls.
