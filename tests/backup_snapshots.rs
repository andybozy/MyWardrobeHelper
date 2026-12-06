#![cfg(unix)]

use std::fs;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mywardrobehelper::db;
use serde_json::Value;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};
use tokio::sync::watch;

struct Fixture {
    root: PathBuf,
    data: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "wardrobe-snapshot-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();

        let tools = root.join("tools");
        fs::create_dir(&tools).unwrap();
        let codex = tools.join("codex");
        fs::write(
            &codex,
            "#!/bin/sh\nprintf '%s\\n' 'Fixture analyzer ready'\n",
        )
        .unwrap();
        fs::set_permissions(codex, fs::Permissions::from_mode(0o700)).unwrap();

        let fixture = Self {
            data: root.join("data"),
            root,
        };
        fixture.success(&fixture.data, "init");
        fixture
    }

    fn command(&self, data: &Path, action: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mywardrobehelper"));
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("MYWARDROBEHELPER_") {
                command.env_remove(name);
            }
        }
        command
            .env("PATH", self.root.join("tools"))
            .arg("--data-dir")
            .arg(data)
            .arg(action)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn success(&self, data: &Path, action: &str) -> Output {
        let output = self.command(data, action).output().unwrap();
        assert_success(action, &output);
        output
    }

    fn database(&self) -> PathBuf {
        self.data.join("wardrobe.sqlite3")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn assert_success(action: &str, output: &Output) {
    assert!(
        output.status.success(),
        "{action} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn artifacts(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort_unstable();
    for file in &files {
        let metadata = fs::symlink_metadata(file).unwrap();
        assert!(metadata.is_file(), "unexpected staging entry {file:?}");
        assert_eq!(file.extension().unwrap(), extension);
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    }
    files
}

async fn inspect_database(path: &Path, expected_items: i64) {
    let options = SqliteConnectOptions::new().filename(path).read_only(true);
    let mut connection = SqliteConnection::connect_with(&options).await.unwrap();
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut connection)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    let violations = sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(&mut connection)
        .await
        .unwrap();
    assert!(violations.is_empty());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM items")
        .fetch_one(&mut connection)
        .await
        .unwrap();
    assert_eq!(count, expected_items, "items in {path:?}");
    if expected_items == 1 {
        let relation: (String, String) = sqlx::query_as(
            "SELECT items.name, locations.name FROM items
             JOIN locations ON locations.id = items.current_location_id",
        )
        .fetch_one(&mut connection)
        .await
        .unwrap();
        assert_eq!(
            relation,
            ("Uncheckpointed coat".into(), "Fixture rack".into())
        );
        let media: String = sqlx::query_scalar("SELECT relative_file_path FROM item_media")
            .fetch_one(&mut connection)
            .await
            .unwrap();
        assert_eq!(media, "media/items/coat/photo.png");
    }
    connection.close().await.unwrap();
}

#[tokio::test]
async fn backup_and_export_publish_complete_empty_snapshots_for_fresh_data() {
    let fixture = Fixture::new();
    fixture.success(&fixture.data, "backup");
    fixture.success(&fixture.data, "export");

    let files = artifacts(&fixture.data.join("backups"), "sqlite3");
    assert_eq!(files.len(), 1);
    inspect_database(&files[0], 0).await;

    let files = artifacts(&fixture.data.join("exports"), "json");
    assert_eq!(files.len(), 1);
    let export: Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    for field in [
        "items",
        "item_media",
        "locations",
        "movements",
        "trips",
        "trip_items",
        "physical_tags",
    ] {
        assert!(export[field].as_array().unwrap().is_empty(), "{field}");
    }
    assert_eq!(export["notes"]["media_files_included"], false);
}

#[tokio::test]
async fn concurrent_backup_processes_capture_uncheckpointed_wal_and_restore_for_doctor() {
    let fixture = Fixture::new();
    let mut writer = db::open_connection(&fixture.database()).await.unwrap();
    sqlx::raw_sql(
        "PRAGMA wal_autocheckpoint=0;
         PRAGMA wal_checkpoint(TRUNCATE);
         BEGIN;
         INSERT INTO locations (id, name, location_type)
             VALUES ('rack', 'Fixture rack', 'closet');
         INSERT INTO items (id, name, current_location_id)
             VALUES ('coat', 'Uncheckpointed coat', 'rack');
         INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename, mime_type)
             VALUES ('picture', 'coat', 'image', 'media/items/coat/photo.png', 'photo.png', 'image/png');
         COMMIT;",
    )
    .execute(&mut writer)
    .await
    .unwrap();
    let media_dir = fixture.data.join("media/items/coat");
    fs::create_dir(&media_dir).unwrap();
    fs::write(
        media_dir.join("photo.png"),
        include_bytes!("fixtures/media/swatch.png"),
    )
    .unwrap();
    let wal = fixture.data.join("wardrobe.sqlite3-wal");
    assert!(fs::metadata(wal).unwrap().len() > 0);

    // Copy only the live main file into a fresh path to confirm the new rows are WAL-only.
    let main_file_only = fixture.root.join("without-wal.sqlite3");
    // A separate process avoids closing another descriptor for SQLite's locked inode here.
    let copy = Command::new("/bin/cp")
        .arg(fixture.database())
        .arg(&main_file_only)
        .output()
        .unwrap();
    assert_success("copy live main file without WAL", &copy);
    inspect_database(&main_file_only, 0).await;

    let first = fixture.command(&fixture.data, "backup").spawn().unwrap();
    let second = fixture.command(&fixture.data, "backup").spawn().unwrap();
    let outputs = tokio::task::spawn_blocking(move || {
        (
            first.wait_with_output().unwrap(),
            second.wait_with_output().unwrap(),
        )
    });
    // These local probes open SQLite while the writer in the same process holds WAL locks
    // and the independent backup processes are reading the committed snapshot.
    for _ in 0..8 {
        assert!(
            db::schema_status(&fixture.database())
                .await
                .unwrap()
                .missing_tables
                .is_empty()
        );
    }
    let (first, second) = outputs.await.unwrap();
    assert_success("first concurrent backup", &first);
    assert_success("second concurrent backup", &second);

    let files = artifacts(&fixture.data.join("backups"), "sqlite3");
    assert_eq!(files.len(), 2);
    for file in &files {
        inspect_database(file, 1).await;
    }

    let restored = fixture.root.join("restored");
    fs::DirBuilder::new().mode(0o700).create(&restored).unwrap();
    let restored_db = restored.join("wardrobe.sqlite3");
    fs::copy(&files[0], &restored_db).unwrap();
    inspect_database(&restored_db, 1).await;
    fixture.success(&restored, "init");
    assert!(!restored.join("media/items/coat/photo.png").exists());
    let report = fixture.success(&restored, "doctor");
    let restored_health = String::from_utf8_lossy(&report.stdout);
    assert!(restored_health.contains("PASS [schema]"));
    assert!(restored_health.contains("items: 1, locations: 1, trips: 0"));
    writer.close().await.unwrap();
}

#[tokio::test]
async fn export_reads_one_generation_across_every_table_while_writer_commits() {
    let fixture = Fixture::new();
    let database = fixture.database();
    let mut writer = db::open_connection(&database).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO locations (id, name, location_type) VALUES ('rack', '0', 'closet');
         INSERT INTO items (id, name, current_location_id) VALUES ('coat', '0', 'rack');
         INSERT INTO movements (id, item_id, to_location_id, notes) VALUES ('move', 'coat', 'rack', '0');
         INSERT INTO trips (id, name) VALUES ('trip', '0');
         INSERT INTO trip_items (id, trip_id, item_id, notes) VALUES ('pack', 'trip', 'coat', '0');
         INSERT INTO physical_tags (id, tag_type, external_identifier, label, bound_entity_type, bound_entity_id)
             VALUES ('tag', 'qr', 'fixture-tag', '0', 'item', 'coat');
         INSERT INTO item_media (id, item_id, media_kind, relative_file_path, original_filename, mime_type, caption)
             VALUES ('picture', 'coat', 'image', 'media/items/coat/photo.png', 'photo.png', 'image/png', '0');",
    )
    .execute(&mut writer)
    .await
    .unwrap();

    let (progress, mut generations) = watch::channel(0_u32);
    let (stop, mut shutdown) = watch::channel(false);
    let writes = tokio::spawn(async move {
        for generation in 1_u32.. {
            if *shutdown.borrow() {
                break;
            }
            let mut transaction = writer.begin().await.unwrap();
            let value = generation.to_string();
            for statement in [
                "UPDATE locations SET name = ? WHERE id = 'rack'",
                "UPDATE items SET name = ? WHERE id = 'coat'",
                "UPDATE movements SET notes = ? WHERE id = 'move'",
                "UPDATE trips SET name = ? WHERE id = 'trip'",
                "UPDATE trip_items SET notes = ? WHERE id = 'pack'",
                "UPDATE physical_tags SET label = ? WHERE id = 'tag'",
                "UPDATE item_media SET caption = ? WHERE id = 'picture'",
            ] {
                sqlx::query(statement)
                    .bind(&value)
                    .execute(&mut *transaction)
                    .await
                    .unwrap();
            }
            transaction.commit().await.unwrap();
            progress.send_replace(generation);
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(2)) => (),
                _ = shutdown.changed() => break,
            }
        }
        writer.close().await.unwrap();
    });
    generations.changed().await.unwrap();
    let first = *generations.borrow();

    let mut exports = Vec::new();
    for _ in 0..5 {
        let mut command = fixture.command(&fixture.data, "export");
        exports.push(
            tokio::task::spawn_blocking(move || command.output().unwrap())
                .await
                .unwrap(),
        );
    }
    let last = *generations.borrow();
    stop.send(true).unwrap();
    writes.await.unwrap();
    for output in &exports {
        assert_success("export with active writer", output);
    }
    assert!(last > first, "writer must commit during the export window");

    let files = artifacts(&fixture.data.join("exports"), "json");
    assert_eq!(files.len(), exports.len());
    for file in files {
        let snapshot: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let generation = snapshot["items"][0]["name"].as_str().unwrap();
        for path in [
            "/locations/0/name",
            "/movements/0/notes",
            "/trips/0/name",
            "/trip_items/0/notes",
            "/physical_tags/0/label",
            "/item_media/0/caption",
        ] {
            assert_eq!(
                snapshot.pointer(path).and_then(Value::as_str),
                Some(generation),
                "{path}"
            );
        }
        assert_eq!(snapshot["database_file"], database.to_str().unwrap());
        assert_eq!(snapshot["notes"]["media_files_included"], false);
    }
}

#[tokio::test]
async fn invalid_foreign_key_snapshot_leaves_previous_artifacts_intact_without_partial_output() {
    let fixture = Fixture::new();
    fixture.success(&fixture.data, "backup");
    fixture.success(&fixture.data, "export");
    let backups = fixture.data.join("backups");
    let exports = fixture.data.join("exports");
    let prior = [artifacts(&backups, "sqlite3"), artifacts(&exports, "json")].concat();
    let contents: Vec<_> = prior.iter().map(|file| fs::read(file).unwrap()).collect();

    let mut writer = db::open_connection(&fixture.database()).await.unwrap();
    sqlx::raw_sql(
        "PRAGMA foreign_keys=OFF;
         INSERT INTO item_media (id, item_id, media_kind, relative_file_path)
         VALUES ('orphan', 'missing', 'image', 'media/items/missing/fixture.png');",
    )
    .execute(&mut writer)
    .await
    .unwrap();
    writer.close().await.unwrap();

    for action in ["backup", "export"] {
        let output = fixture.command(&fixture.data, action).output().unwrap();
        assert!(
            !output.status.success(),
            "{action} accepted a broken foreign key"
        );
    }
    let after = [artifacts(&backups, "sqlite3"), artifacts(&exports, "json")].concat();
    assert_eq!(after, prior);
    for (file, before) in after.iter().zip(contents) {
        assert_eq!(fs::read(file).unwrap(), before);
    }
}
