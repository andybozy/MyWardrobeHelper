use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};
use tokio::io::AsyncWriteExt;

use crate::error::{AppError, AppResult, MediaError, io_error_path};
use crate::infra::{LogLevel, log_operation, private_fs};

use super::format::{MAX_SNIFF_BYTES, MediaFormat, declared_mime_matches};
use super::recovery::{Identity, remove_identified, sync_parent};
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
    stage_relative_path: String,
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
    data_root: PathBuf,
    path: Option<PathBuf>,
    identity: Option<Identity>,
    new_parent: Option<PathBuf>,
    _recovery_guard: Option<fs::File>,
}

impl MediaUpload {
    pub(super) fn new(
        data_root: &Path,
        directory: &Path,
        relative_directory: Option<String>,
        created_directory: bool,
        original_filename: Option<&str>,
        declared_mime: Option<&str>,
        recovery_guard: Option<fs::File>,
    ) -> AppResult<Self> {
        let mut temporary = TemporaryFile {
            data_root: data_root.to_owned(),
            path: None,
            identity: None,
            new_parent: created_directory.then(|| directory.to_owned()),
            _recovery_guard: recovery_guard,
        };
        let stem = random_stem()?;
        let path = directory.join(format!(".upload-{stem}"));
        temporary.check_parents(&path)?;
        let (file, identity) = create_temporary(&path)?;
        temporary.path = Some(path);
        temporary.identity = Some(identity);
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
        let (relative_file_path, stage_relative_path, destination) =
            if let Some(directory) = self.relative_directory {
                let destination = self.temporary.path().with_file_name(&filename);
                sync_parent(self.temporary.path())?;
                (
                    format!("{directory}/{filename}"),
                    format!("{directory}/.upload-{}", self.stem),
                    Some(destination),
                )
            } else {
                // The local analysis CLI recognizes the file type from a canonical extension.
                let typed_path = self.temporary.path().with_extension(format.extension());
                fs::hard_link(self.temporary.path(), &typed_path)
                    .map_err(io_error_path("prepare typed analysis file", &typed_path))?;
                if let Err(error) =
                    remove_identified(self.temporary.path(), self.temporary.identity(), true)
                {
                    remove_owned_file(&typed_path, self.temporary.identity());
                    return Err(error);
                }
                self.temporary.path = Some(typed_path);
                (String::new(), String::new(), None)
            };

        Ok(StagedMediaFile {
            temporary: self.temporary,
            destination,
            published: None,
            stage_relative_path,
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

    pub(crate) fn stage_relative_path(&self) -> &str {
        &self.stage_relative_path
    }

    pub(crate) fn publish(&mut self) -> AppResult<()> {
        let destination = self
            .destination
            .take()
            .ok_or_else(|| AppError::config("upload has no unpublished item destination"))?;
        let stage = self.temporary.path();
        let identity = self.temporary.identity();
        self.temporary.check_parents(stage)?;
        if Identity::at(stage, true).map_err(io_error_path("check media stage ownership", stage))?
            != identity
        {
            return Err(AppError::config(
                "media staging file changed before publication",
            ));
        }

        // Do not replace an existing destination. The private stage remains a
        // witness for both runtime compensation and startup recovery.
        fs::hard_link(stage, &destination)
            .map_err(io_error_path("publish verified media", &destination))?;
        self.published = Some(destination);
        let destination = self.published.as_deref().expect("published media path");
        if Identity::at(destination, true).map_err(io_error_path(
            "check media publication ownership",
            destination,
        ))? != identity
        {
            return Err(AppError::config(
                "media publication installed a different file",
            ));
        }
        sync_parent(destination)
    }

    pub(crate) fn retain(mut self) {
        self.published.take();
    }

    pub(crate) fn preserve_for_recovery(mut self) {
        self.published.take();
        self.temporary.path.take();
        self.temporary.new_parent.take();
    }
}

impl Drop for StagedMediaFile {
    fn drop(&mut self) {
        if let Some(path) = self.published.take() {
            let identity = self.temporary.identity();
            if self
                .temporary
                .check_parents(&path)
                .and_then(|()| remove_identified(&path, identity, true))
                .and_then(|()| sync_parent(&path))
                .is_err()
            {
                // Keep the durable witness when final cleanup is unconfirmed.
                self.temporary.path.take();
                self.temporary.new_parent.take();
                log_cleanup_failure();
            }
        }
    }
}

impl TemporaryFile {
    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("a private media stage has a path")
    }

    fn check_parents(&self, path: &Path) -> AppResult<()> {
        let directory = path
            .parent()
            .ok_or_else(|| AppError::config("media file has no parent"))?;
        let relative = directory
            .strip_prefix(&self.data_root)
            .map_err(|_| AppError::config("media stage escaped its data directory"))?;
        let mut parent = self.data_root.clone();
        private_fs::ensure_directory(&parent).map_err(io_error_path(
            "validate private media staging parent",
            &parent,
        ))?;
        for component in relative.components() {
            if !matches!(component, std::path::Component::Normal(_)) {
                return Err(AppError::config("invalid private media staging parent"));
            }
            parent.push(component);
            private_fs::ensure_directory(&parent).map_err(io_error_path(
                "validate private media staging parent",
                &parent,
            ))?;
        }
        Ok(())
    }

    fn identity(&self) -> Identity {
        self.identity
            .expect("a private media stage has an identity")
    }
}

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            if self.check_parents(&path).is_ok() {
                remove_owned_file(&path, self.identity());
            } else {
                log_cleanup_failure();
            }
        }
        if let Some(directory) = self.new_parent.take()
            && self.check_parents(&directory).is_ok()
            && private_fs::ensure_directory(&directory).is_ok()
        {
            let _ = fs::remove_dir(directory);
        }
    }
}

impl CaptionSpool {
    pub(super) fn new(
        data_root: &Path,
        directory: &Path,
        recovery_guard: fs::File,
    ) -> AppResult<Self> {
        let path = directory.join(format!(".caption-{}", random_stem()?));
        let (file, identity) = create_temporary(&path)?;
        Ok(Self {
            file,
            _temporary: TemporaryFile {
                data_root: data_root.to_owned(),
                path: Some(path),
                identity: Some(identity),
                new_parent: None,
                _recovery_guard: Some(recovery_guard),
            },
        })
    }
}

fn create_temporary(path: &Path) -> AppResult<(tokio::fs::File, Identity)> {
    let file = private_fs::open_options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error_path("create private media stage", path))?;
    let identity = Identity::from_file(&file, true)
        .map_err(io_error_path("identify private media stage", path))?;
    Ok((tokio::fs::File::from_std(file), identity))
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

fn remove_owned_file(path: &Path, identity: Identity) {
    if remove_identified(path, identity, true)
        .and_then(|()| sync_parent(path))
        .is_err()
    {
        log_cleanup_failure();
    }
}

fn log_cleanup_failure() {
    log_operation(
        LogLevel::Warn,
        "media.storage",
        "Could not discard unused media staging file",
        serde_json::json!({}),
    );
}

pub(crate) fn remove_abandoned_analysis_stage(path: &Path) -> AppResult<()> {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Ok(());
    };
    let Some(body) = name.strip_prefix(".upload-") else {
        return Ok(());
    };
    let (stem, extension) = body
        .split_once('.')
        .map_or((body, None), |(stem, ext)| (stem, Some(ext)));
    if stem.len() != 32
        || !stem
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        || extension.is_some_and(|ext| !matches!(ext, "jpg" | "png"))
    {
        return Ok(());
    }

    let (identity, links) = match Identity::at_info(path, true) {
        Ok(result) => result,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(io_error_path(
                "inspect an abandoned Codex image stage",
                path,
            )(error));
        }
    };
    let raw = path.with_file_name(format!(".upload-{stem}"));
    if links != 1
        && !match extension {
            Some(_) => Identity::at(&raw, true).is_ok_and(|other| other == identity),
            None => ["jpg", "png"].into_iter().any(|extension| {
                Identity::at(&raw.with_extension(extension), true)
                    .is_ok_and(|other| other == identity)
            }),
        }
    {
        return Err(AppError::config(
            "abandoned Codex image stage has an unknown hard link",
        ));
    }
    remove_identified(path, identity, true)
}
