# Private local storage

On Unix, the server creates private data directories with mode `0700` and files with mode `0600`. The covered data includes the SQLite database and journal files, CA keys, the MCP bridge credential, uploaded media, backup and export files, logs, and temporary Codex analysis files. The process gives Codex the same restrictive default for files it creates during analysis. On other platforms, configure the operating system to restrict data-directory access to the account running the server.

Use the same data directory for all commands. `doctor` reports existing Unix mode and ownership problems. To tighten modes on files and directories owned by the account running the command, use the explicit repair while the server is stopped.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" doctor
cargo run --locked --release -- --data-dir "$wardrobe_data" doctor --fix-permissions
```

The repair reports each changed path with its previous and new octal modes. Keep this output if you need to restore a previous mode through the operating system. Repair changes permissions only and refuses symbolic links, hard-linked files, and paths owned by another user. It covers managed storage names and leaves unrelated files alone. Investigate any refused path locally before restarting the service.

There are separate JSONL operational and audit logs. Each log stream rotates after approximately 5 MiB and retains up to three older files beside the active log. The server redacts sensitive fields and recognizable credentials before writing logs or displaying older issue summaries. Keep the directory permissions private because diagnostic records may contain operational details.

## Wardrobe media

Uploads use private temporary files on the destination filesystem. The service validates every file before publishing the batch and recording it in SQLite. Cancelling an upload during staging releases its temporary files. The optional caption applies to the whole batch.

Older media is checked again when opened. For example, a stored PNG recorded with a video extension is served as `image/png`. A file whose content the backend cannot verify returns HTTP 415. The operator can inspect the original file locally, convert it to a supported format and attach the converted copy. [Media formats and limits](API.md#media-upload-and-download)

### Interrupted media operations

The server records each validated upload in SQLite before publishing its files. The batch becomes visible when its metadata commits. Removing an attachment or an item queues the corresponding files in the same transaction that removes the records. Historical records can share a file. The server keeps it until its last reference is removed. Before deleting the bytes it checks that the current file still has the identity recorded for deletion. If a replacement occupies that path, the server preserves it and leaves a warning for the operator.

Starting `run`, `serve` or `mcp serve` retries interrupted work. An active upload holds a filesystem lock while it owns a staged file. Recovery waits for a later opportunity if another process holds that lock. A deleted attachment disappears from the API immediately. If the operating system prevents final cleanup, the corresponding work remains queued and the server records a warning. Fix the underlying storage or permission issue and restart the server to retry. Keep the private stage files and the media directory together while recovering. [Backup contents and recovery](BACKUP.md)

Migration 0006 adds publication and deletion queues. To return to an older version, stop the servers and restore a pre-upgrade SQLite snapshot, its matching media directory and its CA into a fresh data directory. Keep the original data directory until the restored instance passes `doctor` and its attachments open.

## Temporary photo analysis files

The backend stages the selected image under `codex/` in its data directory. During analysis, a private `analysis-*` directory holds that image, the result schema and the structured response. Finishing or cancelling the request releases these files. Starting `run`, `serve` or `mcp serve` retries interrupted cleanup, including workspaces from the previous release.

The owner-only `codex/.recovery.lock` coordinates staging, analysis and recovery between backend processes. Keep the lock in place. If another process is analysing a photo, recovery defers until a later startup. Recovery preserves unfamiliar entries and symbolic links. [Analysis limits and model access](CODEX_SETUP.md#photo-analysis-runtime)

Stop the service normally before upgrading. After a forced termination on Unix, a child that retained its inherited read-only lock can keep its workspace in use. Let the old analyzer exit, then restart to retry cleanup. When upgrading from a release that predates the lock, verify that the previous backend and its analyzer have both exited.

## Upgrade a legacy CA

An older local CA may omit the Key Usage extension required by strict TLS clients. If your client rejects that CA after upgrading, check and repair the stored modes. Stop the HTTP and MCP servers before changing the CA. Then read and verify the current public fingerprint on the server computer.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" doctor --fix-permissions
old_ca_fingerprint="$(cargo run --locked --release -- --data-dir "$wardrobe_data" operator trust)"
cargo run --locked --release -- --data-dir "$wardrobe_data" operator repair-ca "$old_ca_fingerprint"
new_ca_fingerprint="$(cargo run --locked --release -- --data-dir "$wardrobe_data" operator trust)"
cargo run --locked --release -- --data-dir "$wardrobe_data" operator ca > wardrobe-ca.der
```

Check the new fingerprint and distribute it with the public DER file through a trusted channel. Configure each companion to trust the new fingerprint and re-enroll it. Wardrobe rows, media and the previous CA files are preserved. The old device sessions are invalidated.

To reselect the previous CA, stop the servers again and supply both fingerprints. Devices must still re-enroll after rollback.

```bash
cargo run --locked --release -- --data-dir "$wardrobe_data" operator restore-ca "$new_ca_fingerprint" "$old_ca_fingerprint"
```
