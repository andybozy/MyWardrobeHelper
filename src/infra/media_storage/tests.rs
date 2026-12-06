use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::AsyncReadExt;

use super::*;

const IMAGE: &[u8] = include_bytes!("../../../tests/fixtures/media/swatch.png");
const MP4: &[u8] = include_bytes!("../../../tests/fixtures/media/clip.mp4");
const MOV: &[u8] = include_bytes!("../../../tests/fixtures/media/clip.mov");

struct Fixture {
    root: PathBuf,
    storage: MediaStorage,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mwh-media-stage-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).expect("create isolated media fixture");
        let storage = MediaStorage::new(root.join("data"));
        Self { root, storage }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn staged_upload_is_private_drops_on_abort_and_keeps_canonical_path_after_commit() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let item_dir = storage.data_dir.join("media/items/synthetic");
    let mut upload = storage
        .begin_upload("synthetic", Some("source.html"), None)
        .await
        .unwrap();
    for bytes in IMAGE.chunks(5) {
        upload.write_chunk(bytes).await.unwrap();
    }
    let mut staged = upload.finish().await.unwrap();
    assert!(staged.path().exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(staged.path()).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&item_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    assert!(staged.relative_file_path.ends_with(".png"));
    assert_eq!(staged.original_filename, "source.html");
    assert_eq!(staged.format, MediaFormat::Png);
    let hidden = format!(
        "media/items/synthetic/{}",
        staged.path().file_name().unwrap().to_string_lossy()
    );
    assert!(matches!(
        storage.open_verified(&hidden).await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
    let aborted = storage.data_dir.join(&staged.relative_file_path);
    staged.publish().unwrap();
    assert!(aborted.exists());
    drop(staged);
    assert!(!aborted.exists());
    assert!(!item_dir.exists());

    let mut upload = storage
        .begin_upload("synthetic", None, Some("application/octet-stream"))
        .await
        .unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let mut staged = upload.finish().await.unwrap();
    let relative_path = staged.relative_file_path.clone();
    staged.publish().unwrap();
    staged.retain();
    let mut opened = storage.open_verified(&relative_path).await.unwrap();
    assert_eq!(opened.format.mime_type(), "image/png");
    assert_eq!(opened.file_size_bytes, IMAGE.len() as u64);
    let mut bytes = Vec::new();
    opened.file.read_to_end(&mut bytes).await.unwrap();
    assert_eq!(bytes, IMAGE);
}

#[tokio::test]
async fn publication_does_not_replace_an_existing_file_and_conflicting_mime_is_never_written() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let mut rejected = storage
        .begin_upload("rejected", Some("image.png"), Some("image/svg+xml"))
        .await
        .unwrap();
    assert!(matches!(
        rejected.write_chunk(IMAGE).await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
    drop(rejected);
    assert!(!storage.data_dir.join("media/items/rejected").exists());

    let mut upload = storage
        .begin_upload("conflicting", None, None)
        .await
        .unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let mut staged = upload.finish().await.unwrap();
    let existing = storage.data_dir.join(&staged.relative_file_path);
    private_fs::write_new(&existing, b"preserve fixture").unwrap();
    assert!(staged.publish().is_err());
    drop(staged);
    assert_eq!(fs::read(&existing).unwrap(), b"preserve fixture");
    assert!(matches!(
        storage
            .open_verified(
                existing
                    .strip_prefix(&storage.data_dir)
                    .unwrap()
                    .to_str()
                    .unwrap()
            )
            .await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
}

#[tokio::test]
async fn analysis_and_caption_stages_are_unlinked_when_their_guards_drop() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let mut upload = storage
        .begin_analysis(Some("/fragment/fixture.jpg"), None)
        .await
        .unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let staged = upload.finish().await.unwrap();
    let path = staged.path().to_owned();
    assert_eq!(path.extension().unwrap(), "png");
    assert_eq!(staged.original_filename, "fixture.jpg");
    drop(staged);
    assert!(!path.exists());

    let mut upload = storage
        .begin_analysis(None, Some("application/octet-stream"))
        .await
        .unwrap();
    assert!(matches!(
        upload.write_chunk(MP4).await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
    drop(upload);
    let spool = storage.caption_spool().await.unwrap();
    let count = || {
        fs::read_dir(storage.data_dir.join("media"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".caption-"))
            .count()
    };
    assert_eq!(count(), 1);
    drop(spool);
    assert_eq!(count(), 0);
    private_fs::ensure_private_file_metadata(&storage.data_dir.join("media/.recovery.lock"))
        .unwrap();
}

#[tokio::test]
async fn upload_guard_counts_bytes_across_chunks_before_writing() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let mut upload = storage.begin_upload("large", None, None).await.unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let chunk = [0; 64 * 1024];
    let padding = MAX_IMAGE_BYTES - IMAGE.len();
    for _ in 0..padding / chunk.len() {
        upload.write_chunk(&chunk).await.unwrap();
    }
    upload
        .write_chunk(&chunk[..padding % chunk.len()])
        .await
        .unwrap();
    assert!(matches!(
        upload.write_chunk(b"x").await,
        Err(AppError::Media(MediaError::TooLarge))
    ));
    drop(upload);
    assert!(!storage.data_dir.join("media/items/large").exists());
}

#[tokio::test]
async fn video_requires_real_container_layout_for_branded_and_classic_files() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    for (bytes, expected) in [(MP4, MediaFormat::Mp4), (MOV, MediaFormat::QuickTime)] {
        let mut upload = storage.begin_upload("branded", None, None).await.unwrap();
        upload.write_chunk(bytes).await.unwrap();
        assert_eq!(upload.finish().await.unwrap().format, expected);
    }
    fn atom(kind: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
        let mut result = ((8 + bytes.len()) as u32).to_be_bytes().to_vec();
        result.extend_from_slice(kind);
        result.extend_from_slice(bytes);
        result
    }
    for (subtype, expected) in [(b"vide", true), (b"soun", false)] {
        let mut handler = b"\0\0\0\0mhlr".to_vec();
        handler.extend_from_slice(subtype);
        let media = atom(b"mdia", &atom(b"hdlr", &handler));
        let movie = atom(b"moov", &atom(b"trak", &media));
        let mut classic = atom(b"wide", &[]);
        classic.extend(atom(b"mdat", &[0; 7]));
        classic.extend(movie);
        let mut upload = storage.begin_upload("classic", None, None).await.unwrap();
        upload.write_chunk(&classic).await.unwrap();
        let finalized = upload.finish().await;
        if expected {
            assert_eq!(finalized.unwrap().format, MediaFormat::QuickTime);
        } else {
            assert!(matches!(
                finalized,
                Err(AppError::Media(MediaError::UnsupportedType))
            ));
        }
    }
}

#[tokio::test]
async fn recovery_waits_for_staging_and_keeps_runtime_workers_available() {
    use std::time::Duration;

    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let upload = storage.begin_upload("active", None, None).await.unwrap();
    assert!(storage.try_media_recovery().unwrap().is_none());
    drop(upload);

    let exclusive = storage.try_media_recovery().unwrap().unwrap();
    let pending = storage.begin_upload("waiting", None, None);
    tokio::pin!(pending);
    assert!(
        tokio::time::timeout(Duration::from_millis(40), &mut pending)
            .await
            .is_err()
    );
    drop(exclusive);
    let waiting = tokio::time::timeout(Duration::from_secs(2), &mut pending)
        .await
        .unwrap()
        .unwrap();
    assert!(storage.try_media_recovery().unwrap().is_none());
    drop(waiting);
    assert!(storage.try_media_recovery().unwrap().is_some());
}

#[tokio::test]
async fn publication_recovery_uses_the_retained_witness_and_preserves_collision_evidence() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let mut upload = storage.begin_upload("fixture", None, None).await.unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let mut staged = upload.finish().await.unwrap();
    let stage = staged.stage_relative_path().to_owned();
    let destination = staged.relative_file_path.clone();
    staged.publish().unwrap();
    assert!(storage.data_dir.join(&stage).exists());
    assert!(storage.open_verified(&destination).await.is_ok());
    staged.preserve_for_recovery();

    let guard = storage.try_media_recovery().unwrap().unwrap();
    let final_path = storage.data_dir.join(&destination);
    fs::remove_file(&final_path).unwrap();
    storage
        .reconcile_publication("fixture", &stage, &destination, true)
        .unwrap();
    assert_eq!(fs::read(&final_path).unwrap(), IMAGE);
    assert!(!storage.data_dir.join(&stage).exists());
    storage
        .reconcile_publication("fixture", &stage, &destination, true)
        .unwrap();
    drop(guard);

    let mut upload = storage.begin_upload("fixture", None, None).await.unwrap();
    upload.write_chunk(IMAGE).await.unwrap();
    let mut staged = upload.finish().await.unwrap();
    let stage = staged.stage_relative_path().to_owned();
    let destination = staged.relative_file_path.clone();
    let final_path = storage.data_dir.join(&destination);
    private_fs::write_new(&final_path, b"foreign destination fixture").unwrap();
    assert!(staged.publish().is_err());
    staged.preserve_for_recovery();

    let _guard = storage.try_media_recovery().unwrap().unwrap();
    assert!(
        storage
            .reconcile_publication("fixture", &stage, &destination, false)
            .is_err()
    );
    assert_eq!(
        fs::read(&final_path).unwrap(),
        b"foreign destination fixture"
    );
    assert_eq!(fs::read(storage.data_dir.join(&stage)).unwrap(), IMAGE);
}

#[tokio::test]
async fn orphan_cleanup_excludes_unresolved_stages_and_ignores_foreign_names() {
    use std::collections::HashSet;

    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let guard = storage.media_write_guard().await.unwrap();
    let directory = storage.data_dir.join("media/items/synthetic");
    private_fs::create_dir_all(&directory).unwrap();
    let orphan = directory.join(".upload-00000000000000000000000000000001");
    let hold_relative = "media/items/synthetic/.upload-00000000000000000000000000000002";
    let hold = storage.data_dir.join(hold_relative);
    let foreign = directory.join(".upload-0000000000000000000000000000000G");
    let caption = storage
        .data_dir
        .join("media/.caption-00000000000000000000000000000003");
    for path in [&orphan, &hold, &foreign, &caption] {
        private_fs::write_new(path, b"synthetic stage").unwrap();
    }
    #[cfg(unix)]
    let symlink = {
        let path = directory.join(".upload-00000000000000000000000000000004");
        std::os::unix::fs::symlink(&foreign, &path).unwrap();
        path
    };
    drop(guard);

    let _guard = storage.try_media_recovery().unwrap().unwrap();
    let exclude = HashSet::from([hold_relative.to_owned()]);
    storage.remove_abandoned_stages(&exclude).unwrap();
    storage.remove_abandoned_stages(&exclude).unwrap();
    assert!(!orphan.exists());
    assert!(!caption.exists());
    assert!(hold.exists());
    assert!(foreign.exists());
    #[cfg(unix)]
    assert!(fs::symlink_metadata(&symlink).unwrap().is_symlink());
}

#[tokio::test]
async fn queued_removal_protects_a_replacement_and_requires_recorded_identity() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let media = storage
        .store_item_media("fixture", None, IMAGE)
        .await
        .unwrap();
    let relative = &media.relative_file_path;
    let old = storage
        .queued_media_identity("fixture", relative)
        .unwrap()
        .unwrap();
    let path = storage.data_dir.join(relative);
    let retired = path.with_file_name("original.fixture");
    fs::rename(&path, &retired).unwrap();
    private_fs::write_new(&path, b"replacement fixture").unwrap();
    assert!(
        storage
            .remove_queued_media("fixture", relative, Some(&old))
            .is_err()
    );
    assert!(
        storage
            .remove_queued_media("fixture", relative, None)
            .is_err()
    );
    assert_eq!(fs::read(&path).unwrap(), b"replacement fixture");
    assert_eq!(fs::read(&retired).unwrap(), IMAGE);
    fs::remove_file(&path).unwrap();
    fs::rename(&retired, &path).unwrap();

    // Recapture in the test after the rename, which can conservatively update
    // change time on Unix filesystems that do not have immutable creation time.
    let live = storage
        .queued_media_identity("fixture", relative)
        .unwrap()
        .unwrap();
    fs::write(&path, b"in-place replacement fixture").unwrap();
    assert!(
        storage
            .remove_queued_media("fixture", relative, Some(&live))
            .is_err()
    );
    let replacement = storage
        .queued_media_identity("fixture", relative)
        .unwrap()
        .unwrap();
    storage
        .remove_queued_media("fixture", relative, Some(&replacement))
        .unwrap();
    storage
        .remove_queued_media("fixture", relative, Some(&replacement))
        .unwrap();
    assert!(!path.exists());
}
