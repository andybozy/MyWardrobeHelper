use std::io::ErrorKind;
use std::path::Path;

use sqlx::SqliteConnection;
use tokio::io::AsyncReadExt;
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};

use crate::domain::{
    AnalyzeItemPhotoInput, ItemMedia, ItemPhotoAnalysisSuggestion, NewItemMediaInput,
};
use crate::error::{AppError, AppResult, ITEM_MISSING, MEDIA_MISSING, MediaError, io_error};
use crate::infra::media_storage::{
    MAX_BATCH_BYTES, MAX_IMAGE_BYTES, MAX_MEDIA_BODY_BYTES, MAX_MEDIA_FILES, StagedMediaFile,
    VerifiedMediaFile,
};
use crate::infra::{AnalysisPermit, LogLevel, log_operation};
use crate::repositories::{
    ItemMediaListing, MediaAttachment, MediaPublication, SqliteWardrobeRepository as Repository,
};

use super::dates::normalize_suggestion_dates;
use super::references::reference_field;
use super::{WardrobeService, audit, require_identifier};

const COPY_CHUNK_BYTES: usize = 64 * 1024;

/// Metadata for an atomic upload, with the caption carried once for the whole batch.
/// The individual records' caption fields are filled by the response adapter.
pub(crate) struct AttachedMediaBatch {
    pub(crate) media: Vec<ItemMedia>,
    pub(crate) caption: Option<String>,
}

struct AwaitingMediaCommit(Option<Vec<StagedMediaFile>>);

impl AwaitingMediaCommit {
    fn take(&mut self) -> Vec<StagedMediaFile> {
        self.0
            .take()
            .expect("published media guards remain owned until the commit outcome")
    }
}

impl Drop for AwaitingMediaCommit {
    fn drop(&mut self) {
        // Runtime shutdown may stop the worker while SQLite is committing. Until the outcome is
        // known, preserve published files for recovery so a committed row cannot lose its file.
        if let Some(files) = self.0.take() {
            files
                .into_iter()
                .for_each(StagedMediaFile::preserve_for_recovery);
        }
    }
}

impl WardrobeService {
    pub async fn attach_item_media(
        &self,
        item_id: &str,
        input: NewItemMediaInput,
    ) -> AppResult<ItemMedia> {
        let item_id = reference_field("item_id", item_id)?;
        let mut upload = self
            .media_storage
            .begin_upload(
                item_id,
                input.original_filename.as_deref(),
                declared_mime(&input.mime_type),
            )
            .await?;
        for chunk in input.bytes.chunks(COPY_CHUNK_BYTES) {
            upload.write_chunk(chunk).await?;
        }
        drop(input.bytes);
        let file = upload.finish().await?;
        let batch = self
            .attach_staged_media(item_id, vec![file], input.caption)
            .await?;
        let mut media = batch
            .media
            .into_iter()
            .next()
            .ok_or_else(|| AppError::config("single media upload returned no record"))?;
        media.caption = batch.caption;
        Ok(media)
    }

    pub(crate) async fn attach_staged_media(
        &self,
        item_id: &str,
        files: Vec<StagedMediaFile>,
        caption: Option<String>,
    ) -> AppResult<AttachedMediaBatch> {
        let item_id = reference_field("item_id", item_id)?;
        let caption = trim_caption(caption);
        validate_batch(item_id, &files, caption.as_deref())?;

        // The worker honors request cancellation before COMMIT starts. Once COMMIT is in flight,
        // it must resolve the database outcome and finish file cleanup even if the request drops.
        let (request, cancellation) = oneshot::channel();
        let service = self.clone();
        let item_id = item_id.to_owned();
        let worker = tokio::spawn(async move {
            let result = service
                .persist_media_batch(item_id, files, caption, cancellation)
                .await;
            if result.is_err() && service.recover_media().await.is_err() {
                log_operation(
                    LogLevel::Warn,
                    "media.recovery",
                    "Media recovery work remains queued",
                    serde_json::json!({"operation": "upload"}),
                );
            }
            result
        });
        let result = worker
            .await
            .map_err(|_| AppError::config("media attachment did not complete"))?;
        drop(request);
        result
    }

    async fn persist_media_batch(
        &self,
        item_id: String,
        mut files: Vec<StagedMediaFile>,
        caption: Option<String>,
        mut cancellation: Receiver<()>,
    ) -> AppResult<AttachedMediaBatch> {
        let publications = files
            .iter()
            .map(|file| publication_for(&item_id, file))
            .collect::<AppResult<Vec<_>>>()?;
        tokio::select! {
            biased;
            _ = &mut cancellation => return Err(cancelled()),
            result = self.repository.register_media_publications(&publications) => result?,
        }

        let mut connection = tokio::select! {
            biased;
            _ = &mut cancellation => return Err(cancelled()),
            connection = self.repository.connect() => connection?,
        };
        let mut transaction = tokio::select! {
            biased;
            _ = &mut cancellation => return Err(cancelled()),
            transaction = Repository::begin_media_attachment(&mut connection) => transaction?,
        };
        let media = tokio::select! {
            biased;
            _ = &mut cancellation => return Err(cancelled()),
            rows = insert_media_batch(&mut transaction, &item_id, &files, &publications, caption.as_deref()) => rows?,
        };

        // The new files are still private from HTTP until their exact rows commit.
        for file in &mut files {
            require_request(&mut cancellation)?;
            file.publish()?;
        }
        require_request(&mut cancellation)?;

        // Clearing the intent and committing the reference are one durable SQLite change.
        for publication in &publications {
            if !Repository::delete_media_publication_on(&mut transaction, publication).await? {
                return Err(AppError::config(
                    "media publication intent changed before commit",
                ));
            }
            require_request(&mut cancellation)?;
        }

        let mut files = AwaitingMediaCommit(Some(files));
        let committed = Repository::commit_media_attachment(transaction).await;
        drop(connection);
        match committed {
            Ok(()) => files.take().into_iter().for_each(StagedMediaFile::retain),
            Err(error) => {
                let Ok(committed) = self.repository.committed_media_after_error(&media).await
                else {
                    log_operation(
                        LogLevel::Warn,
                        "media.storage",
                        "Media commit outcome could not be verified",
                        serde_json::json!({ "attachments": media.len() }),
                    );
                    return Err(error);
                };
                let mut retained = 0;
                for (entry, file) in media.iter().zip(files.take()) {
                    if committed
                        .iter()
                        .any(|(id, path)| id == &entry.id && path == &entry.relative_file_path)
                    {
                        file.retain();
                        retained += 1;
                    }
                }
                if retained != media.len() {
                    return Err(error);
                }
            }
        }
        audit(
            "item.media.attach",
            serde_json::json!({ "item_id": item_id, "attachments": media.len() }),
        );
        Ok(AttachedMediaBatch { media, caption })
    }

    pub(crate) async fn item_media_listing(&self, item_id: &str) -> AppResult<ItemMediaListing> {
        let item_id = reference_field("item_id", item_id)?;
        self.repository
            .start_item_media_listing(item_id)
            .await?
            .ok_or(ITEM_MISSING)
    }

    pub(crate) async fn open_verified_media(
        &self,
        relative_path: &str,
    ) -> AppResult<VerifiedMediaFile> {
        let owner = self
            .repository
            .media_owner_by_relative_path(relative_path)
            .await?
            .ok_or(MEDIA_MISSING)?;
        if !is_scoped_media_path(&owner, relative_path) {
            return Err(MEDIA_MISSING);
        }
        self.media_storage
            .open_verified(relative_path)
            .await
            .map_err(|error| match error {
                AppError::Io { source, .. } if source.kind() == ErrorKind::NotFound => {
                    MEDIA_MISSING
                }
                error => error,
            })
    }

    pub(crate) fn try_begin_photo_analysis(&self) -> AppResult<AnalysisPermit> {
        self.codex_item_analyzer.try_begin_analysis()
    }

    pub async fn analyze_item_photo(
        &self,
        input: AnalyzeItemPhotoInput,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let permit = self.try_begin_photo_analysis()?;
        let mut upload = self
            .media_storage
            .begin_analysis(
                input.original_filename.as_deref(),
                declared_mime(&input.mime_type),
            )
            .await?;
        for chunk in input.bytes.chunks(COPY_CHUNK_BYTES) {
            upload.write_chunk(chunk).await?;
        }
        drop(input.bytes);
        self.analyze_staged_item_photo(upload.finish().await?, permit)
            .await
    }

    pub async fn analyze_item_photo_path(
        &self,
        image_path: &str,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        let permit = self.try_begin_photo_analysis()?;
        let image_path = require_identifier("image path", image_path)?;
        self.analyze_staged_item_photo(
            self.stage_analysis_file(Path::new(image_path)).await?,
            permit,
        )
        .await
    }

    async fn stage_analysis_file(&self, source: &Path) -> AppResult<StagedMediaFile> {
        let mut input = open_analysis_source(source)?;
        let mut upload = self
            .media_storage
            .begin_analysis(source.file_name().and_then(|name| name.to_str()), None)
            .await?;
        let mut bytes = vec![0; COPY_CHUNK_BYTES];
        loop {
            let count = input
                .read(&mut bytes)
                .await
                .map_err(io_error("read analysis image"))?;
            if count == 0 {
                break;
            }
            upload.write_chunk(&bytes[..count]).await?;
        }
        upload.finish().await
    }

    pub(crate) async fn analyze_staged_item_photo(
        &self,
        file: StagedMediaFile,
        permit: AnalysisPermit,
    ) -> AppResult<ItemPhotoAnalysisSuggestion> {
        if !matches!(file.format.mime_type(), "image/jpeg" | "image/png") {
            return Err(MediaError::UnsupportedType.into());
        }
        if file.file_size_bytes > MAX_IMAGE_BYTES as u64 {
            return Err(MediaError::TooLarge.into());
        }
        normalize_suggestion_dates(
            self.codex_item_analyzer
                .analyze_staged(file, permit)
                .await?,
        )
    }
}

fn publication_for(item_id: &str, file: &StagedMediaFile) -> AppResult<MediaPublication> {
    // The verified storage path was allocated with a random 128-bit suffix. Use it for
    // the opaque ID as well, so two runtime processes cannot allocate the same ID by clock.
    let id = Path::new(&file.relative_file_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| AppError::config("staged media has no canonical identifier"))?;
    Ok(MediaPublication {
        media_id: id.to_owned(),
        item_id: item_id.to_owned(),
        final_path: file.relative_file_path.clone(),
        stage_path: file.stage_relative_path().to_owned(),
    })
}

async fn insert_media_batch(
    connection: &mut SqliteConnection,
    item_id: &str,
    files: &[StagedMediaFile],
    publications: &[MediaPublication],
    caption: Option<&str>,
) -> AppResult<Vec<ItemMedia>> {
    if !Repository::item_exists_on(connection, item_id).await? {
        return Err(ITEM_MISSING);
    }
    let start = Repository::next_media_sort_order_on(connection, item_id).await?;
    let mut media = Vec::with_capacity(files.len());
    for (offset, (file, publication)) in files.iter().zip(publications).enumerate() {
        let sort_order = start
            .checked_add(offset as i64)
            .ok_or_else(|| AppError::config("item media sort order is out of range"))?;
        let attachment = MediaAttachment {
            id: &publication.media_id,
            item_id,
            media_kind: file.format.media_kind(),
            relative_file_path: &file.relative_file_path,
            original_filename: &file.original_filename,
            mime_type: file.format.mime_type(),
            file_size_bytes: file.file_size_bytes as i64,
            caption,
            sort_order,
        };
        let created_at = Repository::insert_media_on(connection, &attachment).await?;
        media.push(ItemMedia {
            id: publication.media_id.clone(),
            item_id: item_id.into(),
            media_kind: file.format.media_kind().into(),
            relative_file_path: file.relative_file_path.clone(),
            original_filename: file.original_filename.clone(),
            mime_type: file.format.mime_type().into(),
            file_size_bytes: file.file_size_bytes as i64,
            duration_ms: None,
            width: None,
            height: None,
            caption: None,
            sort_order,
            created_at,
        });
    }
    Ok(media)
}

fn validate_batch(
    item_id: &str,
    files: &[StagedMediaFile],
    caption: Option<&str>,
) -> AppResult<()> {
    if files.is_empty() || files.len() > MAX_MEDIA_FILES {
        return Err(MediaError::InvalidFileCount.into());
    }
    let mut bytes = 0u64;
    for file in files {
        if !is_scoped_media_path(item_id, &file.relative_file_path) {
            return Err(MediaError::InvalidMultipart.into());
        }
        if file.file_size_bytes > file.format.max_size() as u64 {
            return Err(MediaError::TooLarge.into());
        }
        bytes = bytes
            .checked_add(file.file_size_bytes)
            .ok_or(MediaError::TooLarge)?;
    }
    let body_bytes = bytes.saturating_add(caption.map_or(0, |text| text.len() as u64));
    if bytes > MAX_BATCH_BYTES as u64 || body_bytes > MAX_MEDIA_BODY_BYTES as u64 {
        return Err(MediaError::TooLarge.into());
    }
    Ok(())
}

pub(super) fn is_scoped_media_path(item_id: &str, path: &str) -> bool {
    let mut components = path.split('/');
    matches!(
        (components.next(), components.next(), components.next(), components.next(), components.next()),
        (Some("media"), Some("items"), Some(owner), Some(filename), None)
            if owner == item_id && !owner.is_empty() && !owner.starts_with('.')
                && !owner.contains('\\')
                && !filename.is_empty() && !filename.starts_with('.') && !filename.contains('\\')
    )
}

fn trim_caption(caption: Option<String>) -> Option<String> {
    let mut caption = caption?;
    let start = caption.len() - caption.trim_start().len();
    let end = caption.trim_end().len();
    if start >= end {
        return None;
    }
    caption.truncate(end);
    drop(caption.drain(..start));
    Some(caption)
}

fn declared_mime(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

fn open_analysis_source(source: &Path) -> AppResult<tokio::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    #[cfg(not(unix))]
    if !std::fs::metadata(source)
        .map_err(io_error("inspect analysis image"))?
        .is_file()
    {
        return Err(MediaError::UnsupportedType.into());
    }
    let file = options
        .open(source)
        .map_err(io_error("open analysis image"))?;
    let metadata = file
        .metadata()
        .map_err(io_error("inspect analysis image"))?;
    if !metadata.is_file() {
        return Err(MediaError::UnsupportedType.into());
    }
    if metadata.len() > MAX_IMAGE_BYTES as u64 {
        return Err(MediaError::TooLarge.into());
    }
    Ok(tokio::fs::File::from_std(file))
}

fn require_request(cancellation: &mut Receiver<()>) -> AppResult<()> {
    match cancellation.try_recv() {
        Err(TryRecvError::Empty) => Ok(()),
        _ => Err(cancelled()),
    }
}

fn cancelled() -> AppError {
    AppError::config("media attachment request cancelled before commit")
}
