use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode};
use sqlx::{Connection, Row, SqliteConnection};

use crate::error::{AppError, AppResult};
use crate::infra::{LogLevel, log_operation, private_fs};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

const EXPECTED_TABLES: &[&str] = &[
    "items",
    "item_media",
    "locations",
    "movements",
    "trips",
    "trip_items",
    "physical_tags",
    "pairing_approvals",
    "trusted_devices",
    "device_sessions",
    "operator_login",
    "authority_anchor",
    "device_challenges",
    "media_publications",
    "media_deletions",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub applied_migration_count: usize,
    pub known_tables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaStatus {
    pub applied_migration_count: usize,
    pub missing_tables: Vec<String>,
    pub known_tables: Vec<String>,
}

pub async fn migrate_database(database_file: &Path) -> AppResult<MigrationReport> {
    log_operation(
        LogLevel::Info,
        "db.migrate",
        "Applying SQLite migrations",
        serde_json::json!({
            "database_file": database_file.display().to_string(),
        }),
    );
    let mut connection = connect(database_file, true).await?;
    MIGRATOR
        .run(&mut connection)
        .await
        .map_err(|error| AppError::database("run SQLite migrations", error.into()))?;

    let status = schema_status_with_connection(&mut connection).await?;
    log_operation(
        LogLevel::Info,
        "db.migrate",
        "SQLite migrations ready",
        serde_json::json!({
            "database_file": database_file.display().to_string(),
            "applied_migration_count": status.applied_migration_count,
            "known_tables": status.known_tables,
        }),
    );
    Ok(MigrationReport {
        applied_migration_count: status.applied_migration_count,
        known_tables: status.known_tables,
    })
}

pub async fn schema_status(database_file: &Path) -> AppResult<SchemaStatus> {
    let mut connection = open_connection(database_file).await?;
    schema_status_with_connection(&mut connection).await
}

async fn schema_status_with_connection(
    connection: &mut SqliteConnection,
) -> AppResult<SchemaStatus> {
    let rows = sqlx::query(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&mut *connection)
    .await
    .map_err(|error| AppError::database("query SQLite schema tables", error))?;

    let known_tables: Vec<String> = rows
        .into_iter()
        .map(|row| row.try_get::<String, _>("name"))
        .collect::<Result<_, _>>()
        .map_err(|error| AppError::database("read SQLite schema table names", error))?;

    let known_table_set: BTreeSet<&str> = known_tables.iter().map(String::as_str).collect();
    let missing_tables = EXPECTED_TABLES
        .iter()
        .filter(|table| !known_table_set.contains(**table))
        .map(|table| (*table).to_string())
        .collect();

    let applied_migration_count =
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&mut *connection)
            .await
            .map_err(|error| AppError::database("count applied SQLite migrations", error))?;

    Ok(SchemaStatus {
        applied_migration_count: applied_migration_count as usize,
        missing_tables,
        known_tables,
    })
}

pub(crate) fn sidecars(database_file: &Path) -> [PathBuf; 3] {
    ["-wal", "-shm", "-journal"].map(|suffix| {
        let mut path = database_file.as_os_str().to_os_string();
        path.push(suffix);
        path.into()
    })
}

pub(crate) fn check_storage(database_file: &Path) -> AppResult<()> {
    // SQLite owns live database file descriptors. A raw close on the same inode releases
    // process-wide POSIX locks, even locks held by another connection in this process.
    check_database_directory(database_file)?;
    for path in sidecars(database_file) {
        match private_fs::ensure_private_file_metadata(&path) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => {
                return Err(crate::error::io_error_path(
                    "validate private SQLite sidecar; run doctor --fix-permissions",
                    &path,
                )(error));
            }
        }
    }
    private_fs::ensure_private_file_metadata(database_file).map_err(crate::error::io_error_path(
        "validate private SQLite database; run doctor --fix-permissions",
        database_file,
    ))
}

fn check_database_directory(database_file: &Path) -> AppResult<()> {
    let parent = database_file
        .parent()
        .ok_or_else(|| AppError::config("SQLite database requires a data directory"))?;
    private_fs::ensure_directory(parent).map_err(crate::error::io_error_path(
        "validate SQLite data directory",
        parent,
    ))
}

async fn connect(database_file: &Path, create_if_missing: bool) -> AppResult<SqliteConnection> {
    if create_if_missing {
        check_database_directory(database_file)?;
        // SQLite derives WAL, SHM and rollback journal modes from the main file on Unix.
        match private_fs::open_options()
            .write(true)
            .create_new(true)
            .open(database_file)
        {
            Ok(_) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => {
                return Err(crate::error::io_error_path(
                    "create private SQLite database",
                    database_file,
                )(error));
            }
        }
    }
    check_storage(database_file)?;
    let options = SqliteConnectOptions::new()
        .filename(database_file)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal);

    SqliteConnection::connect_with(&options)
        .await
        .map_err(|error| {
            AppError::database(
                format!("open SQLite database {}", database_file.display()),
                error,
            )
        })
}

pub async fn open_connection(database_file: &Path) -> AppResult<SqliteConnection> {
    connect(database_file, false).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::migrate::Migrate;

    #[tokio::test]
    async fn media_recovery_upgrade_preserves_existing_shared_paths() {
        let mut connection = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        connection
            .ensure_migrations_table(&MIGRATOR.table_name)
            .await
            .unwrap();
        for migration in MIGRATOR.iter().filter(|migration| migration.version <= 5) {
            connection
                .apply(&MIGRATOR.table_name, migration)
                .await
                .unwrap();
        }
        let previous = schema_status_with_connection(&mut connection)
            .await
            .unwrap();
        assert_eq!(previous.applied_migration_count, 5);
        assert!(
            previous
                .missing_tables
                .iter()
                .any(|name| name == "media_publications")
        );
        sqlx::raw_sql(
            "INSERT INTO items(id, name) VALUES('fixture', 'Test item');
             INSERT INTO item_media(id, item_id, media_kind, relative_file_path)
             VALUES ('first', 'fixture', 'photo', 'media/items/fixture/shared.png'),
                    ('second', 'fixture', 'photo', 'media/items/fixture/shared.png');",
        )
        .execute(&mut connection)
        .await
        .unwrap();

        for _ in 0..2 {
            MIGRATOR.run(&mut connection).await.unwrap();
            let current = schema_status_with_connection(&mut connection)
                .await
                .unwrap();
            assert!(current.missing_tables.is_empty());
            let counts: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM item_media WHERE relative_file_path = 'media/items/fixture/shared.png'),
                        (SELECT COUNT(*) FROM media_publications), (SELECT COUNT(*) FROM media_deletions)",
            )
            .fetch_one(&mut connection)
            .await
            .unwrap();
            assert_eq!(counts, (2, 0, 0));
        }
    }
}
