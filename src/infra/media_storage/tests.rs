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
        .unwrap();
    assert!(matches!(
        rejected.write_chunk(IMAGE).await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
    drop(rejected);
    assert!(!storage.data_dir.join("media/items/rejected").exists());

    let mut upload = storage.begin_upload("conflicting", None, None).unwrap();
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
        .unwrap();
    assert!(matches!(
        upload.write_chunk(MP4).await,
        Err(AppError::Media(MediaError::UnsupportedType))
    ));
    drop(upload);
    let spool = storage.caption_spool().unwrap();
    let count = || {
        fs::read_dir(storage.data_dir.join("media"))
            .unwrap()
            .count()
    };
    assert_eq!(count(), 1);
    drop(spool);
    assert_eq!(count(), 0);
}

#[tokio::test]
async fn upload_guard_counts_bytes_across_chunks_before_writing() {
    let fixture = Fixture::new();
    let storage = &fixture.storage;
    let mut upload = storage.begin_upload("large", None, None).unwrap();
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
        let mut upload = storage.begin_upload("branded", None, None).unwrap();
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
        let mut upload = storage.begin_upload("classic", None, None).unwrap();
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
