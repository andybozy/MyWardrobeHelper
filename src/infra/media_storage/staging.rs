use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use tokio::io::AsyncWriteExt;

use crate::error::{AppError, AppResult, MediaError, io_error_path};
use crate::infra::{LogLevel, log_operation, private_fs};

use super::format::{MAX_SNIFF_BYTES, MediaFormat, declared_mime_matches};
use super::{MAX_IMAGE_BYTES, MAX_VIDEO_BYTES, source_format};

#[derive(Debug)]
pub(crate) struct MediaUpload {
    file: tokio::fs::File,
    temporary: TemporaryFile,
    relative_directory: Option<String>,
    stem: String,
    original_filename: Option<String>,
    declared_mime: Option<String>,
    prefix: Vec<u8>,
    format: Option<(MediaFormat, bool)>,
    accepted_bytes: usize,
    failed_write: bool,
}

#[derive(Debug)]
pub(crate) struct StagedMediaFile {
    temporary: TemporaryFile,
    destination: Option<PathBuf>,
    published: Option<PathBuf>,
    pub(crate) relative_file_path: String,
    pub(crate) original_filename: String,
    pub(crate) file_size_bytes: u64,
    pub(crate) format: MediaFormat,
}

#[derive(Debug)]
pub(crate) struct CaptionSpool {
    pub(crate) file: tokio::fs::File,
    _temporary: TemporaryFile,
}

#[derive(Debug)]
struct TemporaryFile {
    path: Option<PathBuf>,
    new_parent: Option<PathBuf>,
}

impl MediaUpload {
    pub(super) fn new(
        directory: &Path,
        relative_directory: Option<String>,
        created_directory: bool,
        original_filename: Option<&str>,
        declared_mime: Option<&str>,
    ) -> AppResult<Self> {
        let mut temporary = TemporaryFile {
            path: None,
            new_parent: created_directory.then(|| directory.to_owned()),
        };
        let stem = random_stem()?;
        let path = directory.join(format!(".upload-{stem}"));
        let file = create_temporary(&path)?;
        temporary.path = Some(path);
        Ok(Self {
            file,
            temporary,
            relative_directory,
            stem,
            original_filename: original_filename.and_then(sanitize_filename),
            declared_mime: declared_mime.map(str::to_owned),
            prefix: Vec::new(),
            format: None,
            accepted_bytes: 0,
            failed_write: false,
        })
    }

    pub(crate) async fn write_chunk(&mut self, bytes: &[u8]) -> AppResult<()> {
        if self.failed_write {
            return Err(MediaError::InvalidMultipart.into());
        }
        // A cancelled or failed write cannot later be treated as a complete file.
        self.failed_write = true;
        let size = self
            .accepted_bytes
            .checked_add(bytes.len())
            .ok_or(MediaError::TooLarge)?;
        let analysis = self.relative_directory.is_none();
        let max_possible = if analysis {
            MAX_IMAGE_BYTES
        } else {
            MAX_VIDEO_BYTES
        };
        if size > max_possible {
            return Err(MediaError::TooLarge.into());
        }
        if self.format.is_none() {
            let capture = (MAX_SNIFF_BYTES - self.prefix.len()).min(bytes.len());
            self.prefix.extend_from_slice(&bytes[..capture]);
            self.format = source_format(&self.prefix);
        }
        if let Some((format, _)) = self.format {
            check_format(format, self.declared_mime.as_deref(), analysis)?;
            if size > format.max_size() {
                return Err(MediaError::TooLarge.into());
            }
        } else if self.prefix.len() == MAX_SNIFF_BYTES {
            return Err(MediaError::UnsupportedType.into());
        }
        self.file
            .write_all(bytes)
            .await
            .map_err(|error| AppError::io("write private media staging file", error))?;
        self.accepted_bytes = size;
        self.failed_write = false;
        Ok(())
    }

    pub(crate) async fn finish(mut self) -> AppResult<StagedMediaFile> {
        if self.failed_write {
            return Err(MediaError::InvalidMultipart.into());
        }
        let (format, classic) = self.format.ok_or(MediaError::UnsupportedType)?;
        self.file
            .flush()
            .await
            .map_err(|error| AppError::io("flush private media staging file", error))?;
        self.file
            .sync_all()
            .await
            .map_err(|error| AppError::io("synchronize private media staging file", error))?;
        if format.is_video() {
            super::video::verify_video(&mut self.file, self.accepted_bytes as u64, classic).await?;
        }
        drop(self.file);

        let filename = format!("media-{}.{}", self.stem, format.extension());
        let (relative_file_path, destination) = if let Some(directory) = self.relative_directory {
            let destination = self.temporary.path().with_file_name(&filename);
            (format!("{directory}/{filename}"), Some(destination))
        } else {
            // The local analysis CLI recognizes the file type from a canonical extension.
            let typed_path = self.temporary.path().with_extension(format.extension());
            fs::hard_link(self.temporary.path(), &typed_path)
                .map_err(io_error_path("prepare typed analysis file", &typed_path))?;
            if let Err(error) = fs::remove_file(self.temporary.path()) {
                remove_owned_file(&typed_path);
                return Err(AppError::io("move private analysis file", error));
            }
            self.temporary.path = Some(typed_path);
            (String::new(), None)
        };

        Ok(StagedMediaFile {
            temporary: self.temporary,
            destination,
            published: None,
            relative_file_path,
            original_filename: self
                .original_filename
                .unwrap_or_else(|| format!("upload.{}", format.extension())),
            file_size_bytes: self.accepted_bytes as u64,
            format,
        })
    }
}

impl StagedMediaFile {
    pub(crate) fn path(&self) -> &Path {
        self.temporary.path()
    }

    pub(crate) fn publish(&mut self) -> AppResult<()> {
        let destination = self
            .destination
            .take()
            .ok_or_else(|| AppError::config("upload has no unpublished item destination"))?;
        // A hard link publishes on the same filesystem without overwriting an existing file.
        fs::hard_link(self.temporary.path(), &destination)
            .map_err(io_error_path("publish verified media", &destination))?;
        self.published = Some(destination);
        let stage = self.temporary.path();
        fs::remove_file(stage).map_err(io_error_path("retire private media stage", stage))?;
        self.temporary.path = None;
        #[cfg(unix)]
        {
            let destination = self.published.as_deref().expect("published media path");
            let parent = destination.parent().expect("item media directory");
            fs::File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(io_error_path("synchronize item media directory", parent))?;
        }
        Ok(())
    }

    pub(crate) fn retain(mut self) {
        self.published.take();
    }
}

impl Drop for StagedMediaFile {
    fn drop(&mut self) {
        if let Some(path) = self.published.take() {
            remove_owned_file(&path);
        }
    }
}

impl TemporaryFile {
    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("an unpublished stage has a path")
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            remove_owned_file(&path);
        }
        if let Some(directory) = self.new_parent.take() {
            let _ = fs::remove_dir(directory);
        }
    }
}

impl CaptionSpool {
    pub(super) fn new(directory: &Path) -> AppResult<Self> {
        let path = directory.join(format!(".caption-{}", random_stem()?));
        let file = create_temporary(&path)?;
        Ok(Self {
            file,
            _temporary: TemporaryFile {
                path: Some(path),
                new_parent: None,
            },
        })
    }
}

fn create_temporary(path: &Path) -> AppResult<tokio::fs::File> {
    let file = private_fs::open_options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error_path("create private media stage", path))?;
    Ok(tokio::fs::File::from_std(file))
}

fn random_stem() -> AppResult<String> {
    let mut random = [0; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
    let mut stem = String::with_capacity(random.len() * 2);
    for byte in random {
        write!(stem, "{byte:02x}").expect("writing to a String is infallible");
    }
    Ok(stem)
}

fn check_format(format: MediaFormat, declared_mime: Option<&str>, analysis: bool) -> AppResult<()> {
    if !declared_mime_matches(format, declared_mime)
        || (analysis && !matches!(format, MediaFormat::Jpeg | MediaFormat::Png))
    {
        return Err(MediaError::UnsupportedType.into());
    }
    Ok(())
}

fn sanitize_filename(input: &str) -> Option<String> {
    let basename = input.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let sanitized: String = basename
        .chars()
        .filter(|character| !character.is_control())
        .take(200)
        .collect();
    if sanitized.is_empty() || matches!(sanitized.as_str(), "." | "..") {
        None
    } else {
        Some(sanitized)
    }
}

fn remove_owned_file(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != ErrorKind::NotFound
    {
        log_operation(
            LogLevel::Warn,
            "media.storage",
            "Could not discard unused media staging file",
            serde_json::json!({"error_kind": format!("{:?}", error.kind())}),
        );
    }
}
