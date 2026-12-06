use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{AppError, AppResult};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::infra::{LogLevel, log_operation, private_fs};

#[derive(Debug, Clone)]
pub struct MediaStorage {
    data_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMediaFile {
    pub relative_file_path: String,
    pub original_filename: String,
    pub file_size_bytes: i64,
}

impl MediaStorage {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub async fn store_item_media(
        &self,
        item_id: &str,
        original_filename: Option<&str>,
        bytes: &[u8],
    ) -> AppResult<StoredMediaFile> {
        let safe_original = sanitize_filename(original_filename.unwrap_or("upload.bin"));
        let extension = Path::new(&safe_original)
            .extension()
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty())
            .unwrap_or("bin");
        let stored_filename = format!("{}.{extension}", unique_stem());
        let item_dir = self.item_directory(item_id)?;
        for dir in [
            &self.data_dir,
            &self.data_dir.join("media"),
            &self.data_dir.join("media/items"),
            &item_dir,
        ] {
            private_fs::create_dir_all(dir).map_err(crate::error::io_error_path(
                "create private media directory",
                dir,
            ))?;
        }

        let absolute_path = item_dir.join(&stored_filename);
        let file = private_fs::open_options()
            .write(true)
            .create_new(true)
            .open(&absolute_path)
            .map_err(crate::error::io_error_path(
                "create private media file",
                &absolute_path,
            ))?;
        let mut file = tokio::fs::File::from_std(file);
        let write = async {
            file.write_all(bytes).await?;
            file.flush().await
        };
        if let Err(error) = write.await {
            drop(file);
            let _ = tokio::fs::remove_file(&absolute_path).await;
            return Err(crate::error::io_error_path(
                "write media file",
                &absolute_path,
            )(error));
        }

        log_operation(
            LogLevel::Info,
            "media.storage",
            "Stored item media on disk",
            serde_json::json!({
                "item_id": item_id,
                "relative_file_path": format!("media/items/{item_id}/{stored_filename}"),
                "original_filename": safe_original,
                "file_size_bytes": bytes.len(),
            }),
        );

        Ok(StoredMediaFile {
            relative_file_path: format!("media/items/{item_id}/{stored_filename}"),
            original_filename: safe_original,
            file_size_bytes: bytes.len() as i64,
        })
    }

    pub async fn read_relative(&self, relative_file_path: &str) -> AppResult<Vec<u8>> {
        let relative_path = validate_relative_path(relative_file_path)?;
        let absolute_path = self.data_dir.join(&relative_path);
        let mut bytes = Vec::new();
        let file = self
            .check_media_parents(&relative_path)
            .and_then(|()| private_fs::open_read(&absolute_path))
            .map_err(crate::error::io_error_path(
                "open media file",
                &absolute_path,
            ))?;
        tokio::fs::File::from_std(file)
            .read_to_end(&mut bytes)
            .await
            .map_err(crate::error::io_error_path(
                "read media file",
                &absolute_path,
            ))?;

        log_operation(
            LogLevel::Debug,
            "media.storage",
            "Read media file from disk",
            serde_json::json!({
                "relative_file_path": relative_file_path,
                "absolute_path": absolute_path.display().to_string(),
                "file_size_bytes": bytes.len(),
            }),
        );

        Ok(bytes)
    }

    pub fn absolute_path(&self, relative_file_path: &str) -> AppResult<PathBuf> {
        let relative_path = validate_relative_path(relative_file_path)?;
        Ok(self.data_dir.join(relative_path))
    }

    pub async fn delete_relative(&self, relative_file_path: &str) -> AppResult<()> {
        let relative_path = validate_relative_path(relative_file_path)?;
        let absolute_path = self.data_dir.join(&relative_path);

        let removal = match self.check_media_parents(&relative_path) {
            Ok(()) => tokio::fs::remove_file(&absolute_path).await,
            Err(error) => Err(error),
        };
        match removal {
            Ok(()) => {
                log_operation(
                    LogLevel::Info,
                    "media.storage",
                    "Deleted media file from disk",
                    serde_json::json!({
                        "relative_file_path": relative_file_path,
                        "absolute_path": absolute_path.display().to_string(),
                    }),
                );
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                log_operation(
                    LogLevel::Warn,
                    "media.storage",
                    "Media file was already missing during delete",
                    serde_json::json!({
                        "relative_file_path": relative_file_path,
                        "absolute_path": absolute_path.display().to_string(),
                    }),
                );
                Ok(())
            }
            Err(error) => Err(AppError::io(
                format!("delete media file {}", absolute_path.display()),
                error,
            )),
        }
    }

    pub async fn remove_item_media_dir_if_empty(&self, item_id: &str) -> AppResult<()> {
        let item_dir = self.item_directory(item_id)?;
        let relative = Path::new("media").join("items").join(item_id);
        match self
            .check_media_parents(&relative)
            .and_then(|()| private_fs::ensure_directory(&item_dir))
        {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(crate::error::io_error_path(
                    "validate item media directory",
                    &item_dir,
                )(error));
            }
        }

        let mut entries = tokio::fs::read_dir(&item_dir).await.map_err(|error| {
            AppError::io(
                format!("read item media directory {}", item_dir.display()),
                error,
            )
        })?;

        if entries
            .next_entry()
            .await
            .map_err(|error| {
                AppError::io(
                    format!("inspect item media directory {}", item_dir.display()),
                    error,
                )
            })?
            .is_some()
        {
            return Ok(());
        }

        tokio::fs::remove_dir(&item_dir).await.map_err(|error| {
            AppError::io(
                format!("remove empty item media directory {}", item_dir.display()),
                error,
            )
        })?;

        log_operation(
            LogLevel::Debug,
            "media.storage",
            "Removed empty item media directory",
            serde_json::json!({
                "item_id": item_id,
                "item_media_dir": item_dir.display().to_string(),
            }),
        );

        Ok(())
    }

    fn item_directory(&self, item_id: &str) -> AppResult<PathBuf> {
        let mut components = Path::new(item_id).components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some() {
            return Err(AppError::invalid_argument(
                "media item identifier must be a single path component",
            ));
        }
        Ok(self.data_dir.join("media/items").join(item_id))
    }

    fn check_media_parents(&self, relative: &Path) -> io::Result<()> {
        private_fs::ensure_directory(&self.data_dir)?;
        let mut path = self.data_dir.clone();
        if let Some(parent) = relative.parent() {
            for component in parent.components() {
                path.push(component);
                private_fs::ensure_directory(&path)?;
            }
        }
        Ok(())
    }
}

fn validate_relative_path(relative_file_path: &str) -> AppResult<PathBuf> {
    let path = PathBuf::from(relative_file_path);
    if path.is_absolute() {
        return Err(AppError::invalid_argument(
            "media path must stay relative to the data directory",
        ));
    }

    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(AppError::invalid_argument(
            "media path must not contain parent directory segments",
        ));
    }

    Ok(path)
}

fn sanitize_filename(input: &str) -> String {
    let mut sanitized = String::with_capacity(input.len());

    for character in input.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
            sanitized.push(character);
        } else if !character.is_whitespace() {
            sanitized.push('_');
        }
    }

    if sanitized.is_empty() {
        "upload.bin".to_string()
    } else {
        sanitized
    }
}

fn unique_stem() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);

    format!("media-{millis}-{counter}")
}
