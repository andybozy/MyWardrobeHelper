use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{AppError, AppResult};
use crate::infra::{LogLevel, log_operation};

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
        let item_dir = self.data_dir.join("media").join("items").join(item_id);

        tokio::fs::create_dir_all(&item_dir)
            .await
            .map_err(|error| {
                AppError::io(
                    format!("create item media directory {}", item_dir.display()),
                    error,
                )
            })?;

        let absolute_path = item_dir.join(&stored_filename);
        tokio::fs::write(&absolute_path, bytes)
            .await
            .map_err(|error| {
                AppError::io(
                    format!("write media file {}", absolute_path.display()),
                    error,
                )
            })?;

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
        let absolute_path = self.data_dir.join(relative_path);
        let bytes = tokio::fs::read(&absolute_path).await.map_err(|error| {
            AppError::io(
                format!("read media file {}", absolute_path.display()),
                error,
            )
        })?;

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

        match tokio::fs::remove_file(&absolute_path).await {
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
        let item_dir = self.data_dir.join("media").join("items").join(item_id);
        if !tokio::fs::try_exists(&item_dir).await.map_err(|error| {
            AppError::io(
                format!("check item media directory {}", item_dir.display()),
                error,
            )
        })? {
            return Ok(());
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
