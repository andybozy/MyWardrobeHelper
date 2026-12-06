mod format;
mod recovery;
mod staging;
mod video;

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::error::{AppError, AppResult, MediaError, io_error_path};
use crate::infra::codex_item_analyzer::workspace;
use crate::infra::{LogLevel, log_operation, private_fs};

pub(crate) use format::{MediaFormat, detect_media_format};
pub(crate) use staging::{
    CaptionSpool, MediaUpload, StagedMediaFile, remove_abandoned_analysis_stage,
};

pub(crate) const MAX_MEDIA_FILES: usize = 8;
pub(crate) const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub(crate) const MAX_VIDEO_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const MAX_BATCH_BYTES: usize = 256 * 1024 * 1024;
pub(crate) const MAX_MEDIA_BODY_BYTES: usize = 257 * 1024 * 1024;
pub(crate) const MAX_ANALYSIS_BODY_BYTES: usize = 21 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct VerifiedMediaFile {
    pub(crate) file: tokio::fs::File,
    pub(crate) file_size_bytes: u64,
    pub(crate) format: MediaFormat,
}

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
        let mut upload = self.begin_upload(item_id, original_filename, None).await?;
        upload.write_chunk(bytes).await?;
        let mut staged = upload.finish().await?;
        staged.publish()?;
        let stored = StoredMediaFile {
            relative_file_path: staged.relative_file_path.clone(),
            original_filename: staged.original_filename.clone(),
            file_size_bytes: staged.file_size_bytes as i64,
        };
        staged.retain();
        Ok(stored)
    }

    pub(crate) async fn begin_upload(
        &self,
        item_id: &str,
        filename: Option<&str>,
        declared_mime: Option<&str>,
    ) -> AppResult<MediaUpload> {
        let dir = self.item_directory(item_id)?;
        let recovery_guard = self.media_write_guard().await?;
        self.create_directory(&self.data_dir.join("media/items"))?;
        let mut directory = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directory.mode(0o700);
        }
        let created = match directory.create(&dir) {
            Ok(()) => true,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                private_fs::ensure_directory(&dir)
                    .map_err(io_error_path("validate private item media directory", &dir))?;
                false
            }
            Err(error) => {
                return Err(io_error_path("create private item media directory", &dir)(
                    error,
                ));
            }
        };
        // A concurrent first upload may have created the directory. Either
        // publisher needs the media/items directory entry durable.
        recovery::sync_parent(&dir)?;
        MediaUpload::new(
            &self.data_dir,
            &dir,
            Some(format!("media/items/{item_id}")),
            created,
            filename,
            declared_mime,
            Some(recovery_guard),
        )
    }

    pub(crate) async fn begin_analysis(
        &self,
        filename: Option<&str>,
        declared_mime: Option<&str>,
    ) -> AppResult<MediaUpload> {
        let storage = self.clone();
        let filename = filename.map(str::to_owned);
        let declared_mime = declared_mime.map(str::to_owned);
        tokio::task::spawn_blocking(move || {
            storage.create_directory(&storage.data_dir)?;
            let dir = storage.data_dir.join("codex");
            storage.create_directory(&dir)?;
            let lease = workspace::stage_lease(&dir)?;
            MediaUpload::new(
                &storage.data_dir,
                &dir,
                None,
                false,
                filename.as_deref(),
                declared_mime.as_deref(),
                Some(lease),
            )
        })
        .await
        .map_err(|_| AppError::config("private Codex upload could not be staged"))?
    }

    pub(crate) async fn caption_spool(&self) -> AppResult<CaptionSpool> {
        let recovery_guard = self.media_write_guard().await?;
        CaptionSpool::new(&self.data_dir, &self.data_dir.join("media"), recovery_guard)
    }

    pub(crate) async fn open_verified(&self, relative_path: &str) -> AppResult<VerifiedMediaFile> {
        let relative = validate_relative_path(relative_path)?;
        let mut components = relative.components();
        let has_item_prefix = components.next() == Some(Component::Normal("media".as_ref()))
            && components.next() == Some(Component::Normal("items".as_ref()));
        let _item = components.next();
        let filename = components.next();
        if !has_item_prefix
            || components.next().is_some()
            || !matches!(filename, Some(Component::Normal(name)) if !name.to_string_lossy().starts_with('.'))
        {
            return Err(MediaError::UnsupportedType.into());
        }
        let path = self.data_dir.join(&relative);
        let file = self
            .check_media_parents(&relative)
            .and_then(|()| recovery::open_with_publication_witness(&path))
            .map_err(io_error_path("open verified media", &path))?;
        let file_size_bytes = file
            .metadata()
            .map_err(io_error_path("read verified media metadata", &path))?
            .len();
        let mut file = tokio::fs::File::from_std(file);
        let mut prefix = vec![0; file_size_bytes.min(format::MAX_SNIFF_BYTES as u64) as usize];
        file.read_exact(&mut prefix)
            .await
            .map_err(io_error_path("read verified media header", &path))?;
        let (format, classic) = source_format(&prefix).ok_or(MediaError::UnsupportedType)?;
        if format.is_video() {
            video::verify_video(&mut file, file_size_bytes, classic).await?;
        }
        file.rewind()
            .await
            .map_err(io_error_path("rewind verified media", &path))?;
        Ok(VerifiedMediaFile {
            file,
            file_size_bytes,
            format,
        })
    }

    fn prepare_media_root(&self) -> AppResult<()> {
        self.create_directory(&self.data_dir)?;
        self.create_directory(&self.data_dir.join("media"))
    }

    fn create_directory(&self, path: &Path) -> AppResult<()> {
        private_fs::create_dir_all(path)
            .map_err(io_error_path("create private media directory", path))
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
        let item_path = Path::new(item_id);
        if item_path.file_name() != Some(item_id.as_ref()) {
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

fn source_format(prefix: &[u8]) -> Option<(MediaFormat, bool)> {
    if let Some(format) = detect_media_format(prefix) {
        return Some((format, false));
    }
    video::looks_like_classic_quicktime(prefix).then_some((MediaFormat::QuickTime, true))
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

#[cfg(test)]
mod tests;
