use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufWriter, Write as _};
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use serde::Serialize;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

use crate::db;
use crate::error::{AppError, AppResult, io_error_path};
use crate::infra::private_fs;

const DATABASE_NAME: &str = "snapshot.sqlite3";
const EXPORT_NAME: &str = "payload.json";

pub(super) struct SnapshotStage {
    parent: PathBuf,
    directory: PathBuf,
    nonce: String,
}

impl SnapshotStage {
    pub(super) fn new(parent: &Path) -> AppResult<Self> {
        private_fs::ensure_directory(parent).map_err(io_error_path(
            "validate the snapshot output directory",
            parent,
        ))?;
        let mut bytes = [0; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
        let mut nonce = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            write!(nonce, "{byte:02x}").expect("writing to a String is infallible");
        }
        let directory = parent.join(format!(".snapshot-{nonce}"));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory).map_err(io_error_path(
            "create the private snapshot directory",
            &directory,
        ))?;
        Ok(Self {
            parent: parent.to_owned(),
            directory,
            nonce,
        })
    }

    pub(super) async fn copy_database(&self, source: &Path) -> AppResult<PathBuf> {
        let destination = self.directory.join(DATABASE_NAME);
        // SQLite accepts an empty destination. Reserve it first to set the mode at creation.
        create_file(&destination)?;
        let name = destination
            .to_str()
            .ok_or_else(|| AppError::config("SQLite snapshot path must be valid UTF-8"))?;
        let mut live = db::open_connection(source).await?;
        sqlx::query("VACUUM main INTO ?")
            .bind(name)
            .execute(&mut live)
            .await
            .map_err(|error| AppError::database("create a consistent SQLite snapshot", error))?;
        live.close()
            .await
            .map_err(|error| AppError::database("close the source snapshot connection", error))?;

        let options = SqliteConnectOptions::new()
            .filename(&destination)
            .read_only(true);
        let mut snapshot = SqliteConnection::connect_with(&options)
            .await
            .map_err(|error| {
                AppError::database("open the SQLite snapshot for validation", error)
            })?;
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check(1)")
            .fetch_one(&mut snapshot)
            .await
            .map_err(|error| AppError::database("check snapshot integrity", error))?;
        if integrity != "ok" {
            return Err(AppError::config(
                "the SQLite snapshot failed the integrity check",
            ));
        }
        if sqlx::query("PRAGMA foreign_key_check")
            .fetch_optional(&mut snapshot)
            .await
            .map_err(|error| AppError::database("check snapshot foreign keys", error))?
            .is_some()
        {
            return Err(AppError::config(
                "the SQLite snapshot contains inconsistent foreign keys",
            ));
        }
        snapshot
            .close()
            .await
            .map_err(|error| AppError::database("close the validated SQLite snapshot", error))?;
        Ok(destination)
    }

    pub(super) fn publish_database(&self, timestamp: u128) -> AppResult<PathBuf> {
        self.publish(
            &self.directory.join(DATABASE_NAME),
            &format!("wardrobe-{timestamp}-{}.sqlite3", self.nonce),
        )
    }

    pub(super) fn publish_json<T: Serialize>(
        &self,
        timestamp: u128,
        value: &T,
    ) -> AppResult<PathBuf> {
        let path = self.directory.join(EXPORT_NAME);
        let mut writer = BufWriter::new(create_file(&path)?);
        serde_json::to_writer_pretty(&mut writer, value)
            .map_err(|error| AppError::config(format!("serialize export JSON: {error}")))?;
        writer
            .flush()
            .map_err(io_error_path("flush the private JSON export", &path))?;
        drop(writer);
        self.publish(
            &path,
            &format!("wardrobe-export-{timestamp}-{}.json", self.nonce),
        )
    }

    fn publish(&self, source: &Path, filename: &str) -> AppResult<PathBuf> {
        private_fs::open_read(source)
            .and_then(|file| file.sync_all())
            .map_err(io_error_path("synchronize the staged snapshot", source))?;
        let destination = self.parent.join(filename);
        // Both filesystems are identical because the stage lives inside the output directory.
        fs::hard_link(source, &destination).map_err(io_error_path(
            "publish the verified snapshot without replacement",
            &destination,
        ))?;
        if let Err(error) = fs::remove_file(source).and_then(|()| sync_directory(&self.parent)) {
            let _ = fs::remove_file(&destination);
            let _ = sync_directory(&self.parent);
            return Err(io_error_path(
                "finish publishing the verified snapshot",
                &destination,
            )(error));
        }
        Ok(destination)
    }
}

impl Drop for SnapshotStage {
    fn drop(&mut self) {
        let database_file = self.directory.join(DATABASE_NAME);
        for file in db::sidecars(&database_file) {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_file(database_file);
        let _ = fs::remove_file(self.directory.join(EXPORT_NAME));
        let _ = fs::remove_dir(&self.directory);
    }
}

fn create_file(path: &Path) -> AppResult<fs::File> {
    private_fs::open_options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error_path("create a private snapshot file", path))
}

fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        fs::File::open(path)?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}
