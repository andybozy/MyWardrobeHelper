# SQLite backups and JSON exports

Run these commands with the same data directory the server uses.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" backup
cargo run --locked --release -- --data-dir "$wardrobe_data" export
```

`backup` writes a standalone, timestamped SQLite database under `backups/`. It uses [SQLite VACUUM INTO](https://www.sqlite.org/lang_vacuum.html#vacuum_with_an_into_clause), so a server can keep running and committed writes in the WAL can appear in the backup. SQLite selects one coherent point during the command. The completed SQLite file can be copied independently of the live WAL and shared-memory file.

The repository's normal Cargo build bundles SQLite. If a custom build links system SQLite, use version 3.27.0 or newer for snapshot support, or rebuild with the bundled library. Check the linked library version if the command reports a syntax error near `INTO`. [SQLite 3.27.0 release notes](https://sqlite.org/releaselog/3_27_0.html)

`export` writes a timestamped JSON file under `exports/`. Items, media metadata, locations, movements, trips, trip items, and tags all come from one private database snapshot. JSON metadata continues to identify the source data directory, database, and media directory. Use the export to inspect or transfer structured records. Use a SQLite backup when rebuilding a data directory.

Each command checks snapshot integrity and foreign keys before publishing an output. It writes within a private staging directory and publishes a complete file under a unique name. On Unix, staging directories use mode `0700` and output files use mode `0600`. Keep the backup private because SQLite also stores pairing and session metadata. An abrupt process or system termination may leave a hidden `.snapshot-*` directory. Remove such a directory only after confirming the corresponding command has stopped. See [private local storage](STORAGE.md) for filesystem permissions.

## Media and trust material

The SQLite backup and JSON export include media metadata. Save the contents of `media/items/` separately for a media-inclusive backup. Stop mutations while taking the SQLite snapshot and copying the media if those two copies need to represent the same moment.

Preserve the matching private CA files separately if the copied database must retain its existing trust anchor. Keep the CA files private and follow the storage guide for CA recovery and re-enrollment. Log files and the MCP bridge credential also live outside SQLite.

## Verify a backup in a temporary data directory

Set `wardrobe_backup` to the path reported by the backup command. These commands create an isolated layout, copy the backup into it, and check SQLite integrity and foreign keys.

```bash
wardrobe_restore="$(mktemp -d)"
install -m 600 "$wardrobe_backup" "$wardrobe_restore/wardrobe.sqlite3"
cargo run --locked --release -- --data-dir "$wardrobe_restore" init
sqlite3 "$wardrobe_restore/wardrobe.sqlite3" 'PRAGMA integrity_check; PRAGMA foreign_key_check;'
```

The integrity check should print `ok`, and the foreign-key check should return an empty result. Start with the empty temporary directory and install the backup before running `init`. This prevents a journal or WAL from another database being paired with the backup.

If the copied database records a CA trust anchor, restore the matching CA files under `"$wardrobe_restore/certs/"`, including the active generation directory if present. Then run the project's diagnostics on the restored copy.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_restore" doctor
```
