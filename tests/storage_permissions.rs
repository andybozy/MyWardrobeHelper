#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use mywardrobehelper::db;
use mywardrobehelper::infra::MediaStorage;
use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{Connection, SqliteConnection};

struct Fixture {
    root: PathBuf,
    data: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "wardrobe-private-storage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();

        // Doctor can check the Codex process. Use a fixture owned by this test.
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        let codex = bin.join("codex");
        fs::write(
            &codex,
            "#!/bin/sh\nprintf '%s\\n' 'Fixture analyzer ready'\n",
        )
        .unwrap();
        set_mode(&codex, 0o700);

        let fixture = Self {
            data: root.join("data"),
            root,
        };
        fixture.success(&["init"]);
        fixture
    }

    fn command_builder(&self, args: &[&str]) -> Command {
        let path = self.root.join("bin");
        let mut command = Command::new(env!("CARGO_BIN_EXE_mywardrobehelper"));
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("MYWARDROBEHELPER_") {
                command.env_remove(name);
            }
        }
        command
            .env("PATH", path)
            .args(["--data-dir"])
            .arg(&self.data)
            .args(args);
        command
    }

    fn command(&self, args: &[&str]) -> Output {
        self.command_builder(args)
            .output()
            .expect("run the storage fixture command")
    }

    fn success(&self, args: &[&str]) -> Output {
        let output = self.command(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            diagnostic(&output)
        );
        output
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn diagnostic(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn assert_mode(path: &Path, expected: u32) {
    assert_eq!(mode(path), expected, "permissions of {}", path.display());
}

fn set_mode(path: &Path, value: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(value)).unwrap();
}

fn artifact(directory: &Path, extension: &str) -> PathBuf {
    let artifacts: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some(extension))
        .collect();
    assert_eq!(artifacts.len(), 1);
    artifacts.into_iter().next().unwrap()
}

#[tokio::test]
async fn fresh_private_storage_covers_cli_artifacts_and_live_sqlite_sidecars() {
    let fixture = Fixture::new();
    fixture.success(&["backup"]);
    fixture.success(&["export"]);

    assert_mode(&fixture.data, 0o700);
    for relative in [
        "backups",
        "exports",
        "logs",
        "media",
        "media/items",
        "certs",
    ] {
        assert_mode(&fixture.data.join(relative), 0o700);
    }
    for relative in [
        "wardrobe.sqlite3",
        "logs/.logger.lock",
        "logs/operations.log",
        "logs/audit.log",
    ] {
        assert_mode(&fixture.data.join(relative), 0o600);
    }
    assert_mode(&artifact(&fixture.data.join("backups"), "sqlite3"), 0o600);
    assert_mode(&artifact(&fixture.data.join("exports"), "json"), 0o600);

    let file = fixture.data.join("wardrobe.sqlite3");
    let mut writer = db::open_connection(&file).await.unwrap();
    let mut reader = db::open_connection(&file).await.unwrap();
    sqlx::query("INSERT INTO items (id, name) VALUES ('mode-fixture', 'Fixture')")
        .execute(&mut writer)
        .await
        .unwrap();
    let name: String = sqlx::query_scalar("SELECT name FROM items WHERE id = 'mode-fixture'")
        .fetch_one(&mut reader)
        .await
        .unwrap();
    assert_eq!(name, "Fixture");
    assert_mode(&fixture.data.join("wardrobe.sqlite3-wal"), 0o600);
    assert_mode(&fixture.data.join("wardrobe.sqlite3-shm"), 0o600);
    reader.close().await.unwrap();
    writer.close().await.unwrap();
    let options = SqliteConnectOptions::new()
        .filename(&file)
        .journal_mode(SqliteJournalMode::Delete);
    let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
    let mut transaction = connection.begin().await.unwrap();
    sqlx::query("UPDATE items SET name = 'Rollback fixture' WHERE id = 'mode-fixture'")
        .execute(&mut *transaction)
        .await
        .unwrap();
    assert_mode(&fixture.data.join("wardrobe.sqlite3-journal"), 0o600);
    transaction.rollback().await.unwrap();
}

#[tokio::test]
async fn new_media_directory_and_file_are_private() {
    let fixture = Fixture::new();
    let media = MediaStorage::new(fixture.data.clone())
        .store_item_media(
            "fixture-item",
            Some("fixture.png"),
            include_bytes!("fixtures/media/swatch.png"),
        )
        .await
        .unwrap();
    assert_mode(&fixture.data.join("media/items/fixture-item"), 0o700);
    assert_mode(&fixture.data.join(media.relative_file_path), 0o600);
}

#[test]
fn analysis_scratch_is_private_while_external_process_uses_it() {
    let fixture = Fixture::new();
    let codex = fixture.root.join("bin/codex");
    fs::write(
        &codex,
        r#"#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help) exit 0 ;;
        --image) image="$2"; shift ;;
        --output-schema) schema="$2"; shift ;;
        --output-last-message) result="$2"; shift ;;
    esac
    shift
done
mode() {
    PATH=/usr/bin:/bin
    if stat -c '%a' "$1" >/dev/null 2>&1; then
        stat -c '%a' "$1"
    else
        stat -f '%Lp' "$1"
    fi
}
printf '%s\n' '{"summary":"Fixture modes verified","warnings":[]}' > "$result"
[ "$(mode .)" = "700" ]
[ "$(mode "$image")" = "600" ]
[ "$(mode "$schema")" = "600" ]
[ "$(mode "$result")" = "600" ]
"#,
    )
    .unwrap();
    let image = fixture.root.join("fixture.png");
    fs::write(&image, include_bytes!("fixtures/media/swatch.png")).unwrap();
    let mut mcp = fixture
        .command_builder(&["mcp", "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = mcp.stdin.take().unwrap();
        for message in [
            json!({"jsonrpc":"2.0", "id":1, "method":"initialize", "params":{"protocolVersion":"2025-11-25"}}),
            json!({"jsonrpc":"2.0", "method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0", "id":2, "method":"tools/call", "params":{
                "name":"wardrobe.analyze_item_photo","arguments":{"image_path":image}
            }}),
        ] {
            writeln!(&mut stdin, "{message}").unwrap();
        }
    }
    let output = mcp.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", diagnostic(&output));
    let result = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|call| call["id"] == 2)
        .unwrap();
    assert_eq!(
        result.pointer("/result/structuredContent/suggestion/summary"),
        Some(&json!("Fixture modes verified")),
        "{result}"
    );
    let scratch = fixture.data.join("codex");
    assert_eq!(fs::read_dir(&scratch).unwrap().count(), 1);
    assert_mode(&scratch.join(".recovery.lock"), 0o600);
    assert_mode(&scratch, 0o700);
}

#[test]
fn doctor_reports_legacy_permissions_and_repairs_only_on_request() {
    let fixture = Fixture::new();
    fixture.success(&["backup"]);
    fixture.success(&["export"]);
    let archive = artifact(&fixture.data.join("backups"), "sqlite3");
    let export = artifact(&fixture.data.join("exports"), "json");
    let database = fixture.data.join("wardrobe.sqlite3");
    let codex = fixture.data.join("codex");
    let run = codex.join("analysis-fixture");
    let scratch = run.join("result.json");
    fs::create_dir_all(&run).unwrap();
    fs::write(&scratch, b"{\"fixture\":true}\n").unwrap();
    let files = [database, archive, export, scratch];
    let dirs = [
        fixture.data.clone(),
        fixture.data.join("backups"),
        codex,
        run,
    ];
    let originals: Vec<_> = files.iter().map(|path| fs::read(path).unwrap()).collect();
    for file in &files {
        set_mode(file, 0o644);
    }
    for dir in &dirs {
        set_mode(dir, 0o755);
    }

    let report = diagnostic(&fixture.command(&["doctor"]));
    assert!(report.contains("storage_permissions"));
    assert!(report.contains("0644"));
    assert!(report.contains("0755"));
    assert!(report.contains("doctor --fix-permissions"));
    for (path, original) in files.iter().zip(&originals) {
        assert_mode(path, 0o644);
        assert!(&fs::read(path).unwrap() == original);
    }
    for dir in &dirs {
        assert_mode(dir, 0o755);
    }

    let repair = diagnostic(&fixture.success(&["doctor", "--fix-permissions"]));
    assert!(repair.contains("0644 -> 0600"), "{repair}");
    assert!(repair.contains("0755 -> 0700"), "{repair}");
    for (path, original) in files.iter().zip(&originals) {
        assert_mode(path, 0o600);
        assert!(&fs::read(path).unwrap() == original);
    }
    for dir in &dirs {
        assert_mode(dir, 0o700);
    }
    let repeat = diagnostic(&fixture.success(&["doctor", "--fix-permissions"]));
    assert!(!repeat.contains(" -> "), "{repeat}");
}

#[test]
fn storage_permission_repair_refuses_links_and_preserves_outside_files() {
    let fixture = Fixture::new();
    let outside = fixture.root.join("outside");
    fs::create_dir(&outside).unwrap();
    let original = outside.join("original.json");
    fs::write(&original, b"{\"outside\":true}\n").unwrap();
    set_mode(&outside, 0o755);
    set_mode(&original, 0o644);
    let linked_export = fixture.data.join("exports/wardrobe-export-linked.json");
    let linked_backup = fixture.data.join("backups/wardrobe-linked.sqlite3");
    let linked_directory = fixture.data.join("codex");
    let unmanaged = fixture.data.join("exports/unmanaged.json");
    fs::write(&unmanaged, b"unmanaged fixture").unwrap();
    set_mode(&unmanaged, 0o644);
    symlink(&original, &linked_export).unwrap();
    fs::hard_link(&original, &linked_backup).unwrap();
    symlink(&outside, &linked_directory).unwrap();

    let result = fixture.command(&["doctor", "--fix-permissions"]);
    let report = diagnostic(&result);
    assert!(!result.status.success(), "{report}");
    for refused in [&linked_export, &linked_backup, &linked_directory] {
        assert!(
            report.contains(&format!("Refused {}", refused.display())),
            "expected refusal for {} in {report}",
            refused.display()
        );
    }
    assert!(fs::symlink_metadata(&linked_export).unwrap().is_symlink());
    assert!(
        fs::symlink_metadata(&linked_directory)
            .unwrap()
            .is_symlink()
    );
    assert!(linked_backup.is_file());
    assert_mode(&outside, 0o755);
    assert_mode(&original, 0o644);
    assert_mode(&unmanaged, 0o644);
    assert_eq!(fs::read(unmanaged).unwrap(), b"unmanaged fixture");
    assert_eq!(fs::read(&original).unwrap(), b"{\"outside\":true}\n");
}
