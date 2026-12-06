use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, Row, SqliteConnection};

const EXPECTED_TABLES: &[&str] = &[
    "items",
    "item_media",
    "locations",
    "movements",
    "trips",
    "trip_items",
    "physical_tags",
];

#[tokio::test]
async fn init_command_creates_expected_schema_tables() {
    let sandbox = TestSandbox::new();
    let output = Command::new(env!("CARGO_BIN_EXE_mywardrobehelper"))
        .args(["init", "--data-dir"])
        .arg(&sandbox.data_dir)
        .output()
        .expect("run init command");

    assert!(
        output.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let database_file = sandbox.data_dir.join("wardrobe.sqlite3");
    assert!(database_file.is_file(), "database file was not created");

    let mut connection =
        SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&database_file))
            .await
            .expect("connect to initialized sqlite database");

    let rows = sqlx::query(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&mut connection)
    .await
    .expect("query sqlite schema tables");

    let table_names: Vec<String> = rows
        .into_iter()
        .map(|row| row.try_get::<String, _>("name").expect("read table name"))
        .collect();

    for expected in EXPECTED_TABLES {
        assert!(
            table_names.iter().any(|table| table == expected),
            "missing expected table {expected}; tables: {table_names:?}"
        );
    }
}

#[test]
fn serve_guides_clearly_when_data_dir_is_missing() {
    let sandbox = TestSandbox::new();
    let output = Command::new(env!("CARGO_BIN_EXE_mywardrobehelper"))
        .args(["serve", "--data-dir"])
        .arg(&sandbox.data_dir)
        .output()
        .expect("run serve command");

    assert!(!output.status.success(), "serve should fail before init");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("run `cargo run -- init`"),
        "serve error should guide the user clearly, got: {stderr}"
    );
}

#[tokio::test]
async fn v3_operator_upgrade_retires_old_approval_secrets_and_rolls_back_on_failure() {
    let sandbox = TestSandbox::new();
    let mut conn = prior_schema(&sandbox, 3).await;
    sqlx::raw_sql(
        "INSERT INTO items (id, name) VALUES ('sample', 'Example');
         INSERT INTO pairing_approvals (id, pairing_code, status, expires_at) VALUES
            ('open', 'fixture-one', 'pending', datetime('now', '+1 day')),
            ('used', 'fixture-two', 'consumed', CURRENT_TIMESTAMP);
         CREATE TRIGGER reject_fixture_upgrade BEFORE UPDATE ON pairing_approvals
            BEGIN SELECT RAISE(ABORT, 'fixture interruption'); END;",
    )
    .execute(&mut conn)
    .await
    .unwrap();
    let migrator = sqlx::migrate!();
    assert!(migrator.run(&mut conn).await.is_err());
    let partial: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE name='operator_login'")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(partial, 0);
    sqlx::query("DROP TRIGGER reject_fixture_upgrade")
        .execute(&mut conn)
        .await
        .unwrap();
    migrator.run(&mut conn).await.unwrap();
    let approvals: Vec<(String, String, String)> =
        sqlx::query_as("SELECT id, status, pairing_code FROM pairing_approvals ORDER BY id")
            .fetch_all(&mut conn)
            .await
            .unwrap();
    assert_eq!(
        approvals,
        vec![
            ("open".into(), "expired".into(), "retired:open".into()),
            ("used".into(), "consumed".into(), "retired:used".into()),
        ]
    );
    let preserved: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM items WHERE id='sample' AND name='Example'")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(preserved, 1);
}

#[tokio::test]
async fn v4_upgrade_preserves_wardrobe_and_requires_repair_for_earlier_devices() {
    let sandbox = TestSandbox::new();
    let mut conn = prior_schema(&sandbox, 4).await;
    sqlx::raw_sql(
        "INSERT INTO items (id, name) VALUES ('sample', 'Example');
         INSERT INTO trusted_devices (id, display_name, certificate_pem, certificate_fingerprint_sha256, status)
           VALUES ('earlier','Demo','synthetic','example-old','active'),
                  ('removed','Demo','synthetic','example-removed','revoked');
         INSERT INTO device_sessions (id, device_id, session_token_sha256, status, transport_kind, expires_at)
           VALUES ('earlier-lease','earlier','synthetic digest','active','http',datetime('now','+1 minute'));"
    ).execute(&mut conn).await.unwrap();
    sqlx::migrate!().run(&mut conn).await.unwrap();
    let states: Vec<(String, String)> =
        sqlx::query_as("SELECT id, status FROM trusted_devices ORDER BY id")
            .fetch_all(&mut conn)
            .await
            .unwrap();
    assert_eq!(
        states,
        vec![
            ("earlier".into(), "repair_required".into()),
            ("removed".into(), "revoked".into())
        ]
    );
    let lease: (String, String) =
        sqlx::query_as("SELECT status, end_reason FROM device_sessions WHERE id='earlier-lease'")
            .fetch_one(&mut conn)
            .await
            .unwrap();
    assert_eq!(lease, ("closed".into(), "security-upgrade".into()));
    let name: String = sqlx::query_scalar("SELECT name FROM items WHERE id='sample'")
        .fetch_one(&mut conn)
        .await
        .unwrap();
    assert_eq!(name, "Example");
}

async fn prior_schema(sandbox: &TestSandbox, version: u32) -> SqliteConnection {
    let earlier = sandbox.root.join("prior-migrations");
    fs::create_dir_all(&earlier).unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    for entry in fs::read_dir(source).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if let Some((number, _)) = name.split_once('_')
            && number.parse::<u32>().is_ok_and(|n| n <= version)
        {
            fs::copy(&path, earlier.join(name)).unwrap();
        }
    }
    let opts = SqliteConnectOptions::new()
        .filename(sandbox.root.join("fixture.sqlite3"))
        .create_if_missing(true);
    let mut conn = SqliteConnection::connect_with(&opts).await.unwrap();
    sqlx::migrate::Migrator::new(earlier)
        .await
        .unwrap()
        .run(&mut conn)
        .await
        .unwrap();
    conn
}

struct TestSandbox {
    root: PathBuf,
    data_dir: PathBuf,
}

impl TestSandbox {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);

        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = env::temp_dir().join(format!(
            "mywardrobehelper-schema-test-{}-{}",
            std::process::id(),
            unique
        ));

        Self {
            data_dir: root.join("data"),
            root,
        }
    }
}

impl Drop for TestSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
