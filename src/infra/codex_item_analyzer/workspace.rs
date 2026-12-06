use std::fmt::Write as _;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use ring::rand::{SecureRandom, SystemRandom};

use crate::error::{AnalysisError, AppError, AppResult, io_error_path};
use crate::infra::media_storage::{
    MAX_IMAGE_BYTES, MediaFormat, StagedMediaFile, remove_abandoned_analysis_stage,
};
use crate::infra::{LogLevel, log_operation, private_fs};

const MAX_RESULT_BYTES: usize = 128 * 1024;
const SCHEMA_NAME: &str = "schema.json";
const RESULT_NAME: &str = "result.json";

pub(super) struct AnalysisWorkspace {
    root: PathBuf,
    directory: PathBuf,
    image_path: PathBuf,
    _lease: File,
}

impl AnalysisWorkspace {
    pub(super) fn prepare(work_root: &Path, image: StagedMediaFile) -> AppResult<Self> {
        let extension = match image.format {
            MediaFormat::Jpeg => "jpg",
            MediaFormat::Png => "png",
            _ => return Err(AnalysisError::Failed.into()),
        };
        let verified_size = image.file_size_bytes;
        if !(1..=MAX_IMAGE_BYTES as u64).contains(&verified_size) {
            return Err(AnalysisError::Failed.into());
        }

        let root = canonical_root(work_root)?;
        let source_root = image.path().parent().ok_or(AnalysisError::Failed)?;
        if canonical_root(source_root)? != root
            || !image
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.strip_prefix(".upload-")
                        .and_then(|name| name.strip_suffix(&format!(".{extension}")))
                        .is_some_and(valid_nonce)
                })
        {
            return Err(AnalysisError::Failed.into());
        }

        // Acquire the run lease before dropping the input stage and its original lease.
        let workspace = Self::create(root, extension)?;
        workspace.copy_private_image(image.path(), verified_size)?;
        drop(image);
        Ok(workspace)
    }

    pub(super) fn prepare_readiness(work_root: &Path) -> AppResult<Self> {
        let parent = work_root.parent().ok_or(AnalysisError::Failed)?;
        private_fs::ensure_directory(parent)
            .and_then(|()| private_fs::create_dir_all(work_root))
            .map_err(|error| AppError::io("prepare private Codex readiness root", error))?;
        Self::create(canonical_root(work_root)?, "png")
    }

    fn create(root: PathBuf, extension: &str) -> AppResult<Self> {
        let lease = stage_lease(&root)?;
        let directory = root.join(format!("analysis-{}", nonce()?));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&directory)
            .map_err(io_error_path("create private Codex workspace", &directory))?;
        let image_path = directory.join(format!("item-photo.{extension}"));
        Ok(Self {
            root,
            directory,
            image_path,
            _lease: lease,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.directory
    }

    pub(super) fn retain_lease_in(&self, command: &mut Command) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            use std::os::unix::process::CommandExt;

            let descriptor = self._lease.as_raw_fd();
            // SAFETY: the workspace holds the descriptor through spawn. This
            // hook only changes a descriptor flag in the child using fcntl.
            unsafe {
                command.pre_exec(move || {
                    if libc::fcntl(descriptor, libc::F_SETFD, 0) == -1 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        #[cfg(not(unix))]
        let _ = command;
    }

    pub(super) fn image_path(&self) -> &Path {
        &self.image_path
    }

    pub(super) fn schema_path(&self) -> PathBuf {
        self.directory.join(SCHEMA_NAME)
    }

    pub(super) fn result_path(&self) -> PathBuf {
        self.directory.join(RESULT_NAME)
    }

    pub(super) fn write_schema(&self, bytes: &[u8]) -> AppResult<()> {
        self.validate_directory()?;
        let path = self.schema_path();
        private_fs::write_new(&path, bytes)
            .map_err(io_error_path("write private Codex output schema", &path))
    }

    pub(super) fn read_result(&self) -> AppResult<String> {
        self.validate_directory()?;
        let path = self.result_path();
        private_fs::ensure_private_file_metadata(&path).map_err(|_| AnalysisError::Failed)?;
        let file = private_fs::open_read(&path).map_err(|_| AnalysisError::Failed)?;
        if file.metadata().map_err(|_| AnalysisError::Failed)?.len() > MAX_RESULT_BYTES as u64 {
            return Err(AnalysisError::Failed.into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_RESULT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| AnalysisError::Failed)?;
        if bytes.len() > MAX_RESULT_BYTES {
            return Err(AnalysisError::Failed.into());
        }
        String::from_utf8(bytes).map_err(|_| AnalysisError::Failed.into())
    }

    fn validate_directory(&self) -> AppResult<()> {
        validate_run(&self.root, &self.directory).map_err(io_error_path(
            "validate private Codex workspace",
            &self.directory,
        ))
    }

    fn copy_private_image(&self, source: &Path, verified_size: u64) -> AppResult<()> {
        self.validate_directory()?;
        private_fs::ensure_private_file_metadata(source).map_err(|_| AnalysisError::Failed)?;
        let source = private_fs::open_read(source)
            .map_err(|error| AppError::io("open verified Codex image stage", error))?;
        if source
            .metadata()
            .map_err(|error| AppError::io("inspect Codex image stage", error))?
            .len()
            != verified_size
        {
            return Err(AnalysisError::Failed.into());
        }
        let mut target = private_fs::open_options()
            .write(true)
            .create_new(true)
            .open(&self.image_path)
            .map_err(|error| AppError::io("create the Codex image in its workspace", error))?;
        let copied = io::copy(&mut source.take(verified_size + 1), &mut target)
            .map_err(|error| AppError::io("copy verified Codex image into workspace", error))?;
        if copied != verified_size {
            return Err(AnalysisError::Failed.into());
        }
        target
            .flush()
            .map_err(|error| AppError::io("flush the private Codex image", error))
    }
}

impl Drop for AnalysisWorkspace {
    fn drop(&mut self) {
        if clean_run(&self.root, &self.directory).is_err() {
            pending_cleanup();
        }
    }
}

pub(in crate::infra) fn stage_lease(work_root: &Path) -> AppResult<File> {
    let file = open_lock(work_root, true)?;
    match file.try_lock_shared() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(AnalysisError::Busy.into()),
        Err(TryLockError::Error(error)) => {
            Err(AppError::io("acquire shared Codex scratch lock", error))
        }
    }
}

pub(super) fn recover(work_root: &Path) -> AppResult<()> {
    let root = match fs::symlink_metadata(work_root) {
        Ok(_) => canonical_root(work_root)?,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(AppError::io("inspect the Codex scratch directory", error)),
    };
    let lock = open_lock(&root, false)?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => {
            return Err(AppError::io("acquire exclusive Codex scratch lock", error));
        }
    }

    let entries =
        fs::read_dir(&root).map_err(|error| AppError::io("list Codex scratch entries", error))?;
    for entry in entries {
        let Ok(entry) = entry else {
            pending_cleanup();
            continue;
        };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let path = entry.path();
        let result = if is_reserved_run(name) {
            clean_run(&root, &path)
                .map_err(|error| AppError::io("clean abandoned Codex workspace", error))
        } else if name.starts_with(".upload-") {
            remove_abandoned_analysis_stage(&path)
        } else {
            continue;
        };
        if result.is_err() {
            pending_cleanup();
        }
    }
    Ok(())
}

fn open_lock(work_root: &Path, shared: bool) -> AppResult<File> {
    let root = canonical_root(work_root)?;
    let path = root.join(".recovery.lock");
    let file = private_fs::open_options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|error| AppError::io("open the Codex scratch lock", error))?;
    let file = if shared && cfg!(unix) {
        private_fs::open_read(&path)
            .map_err(|error| AppError::io("open the shared Codex scratch lock", error))?
    } else {
        file
    };
    private_fs::check_file_handle(&file)
        .and_then(|()| private_fs::ensure_private_file_metadata(&path))
        .map_err(|error| AppError::io("validate the private Codex scratch lock", error))?;
    Ok(file)
}

fn canonical_root(work_root: &Path) -> AppResult<PathBuf> {
    let parent = work_root.parent().ok_or(AnalysisError::Failed)?;
    private_fs::ensure_directory(parent)
        .and_then(|()| private_fs::ensure_directory(work_root))
        .and_then(|()| fs::canonicalize(work_root))
        .map_err(|error| AppError::io("validate the private Codex scratch directory", error))
}

fn validate_run(root: &Path, directory: &Path) -> io::Result<()> {
    if directory.parent() != Some(root)
        || !directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_reserved_run)
    {
        return Err(io::Error::other("unexpected Codex scratch directory"));
    }
    private_fs::ensure_directory(root)?;
    private_fs::ensure_directory(directory)
}

fn clean_run(root: &Path, directory: &Path) -> io::Result<()> {
    validate_run(root, directory)?;
    let mut artifacts = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_str()
            .is_some_and(is_reserved_run_artifact)
        {
            artifacts.push(entry.path());
        }
    }
    let mut obstruction = None;
    for path in artifacts {
        match private_fs::ensure_file(&path).and_then(|()| fs::remove_file(path)) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => {
                obstruction.get_or_insert(error);
            }
        }
    }
    if let Some(error) = obstruction {
        return Err(error);
    }
    match fs::remove_dir(directory) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => Ok(()),
        Err(error) => Err(error),
    }
}

fn is_reserved_run(name: &str) -> bool {
    name.strip_prefix("analysis-").is_some_and(|suffix| {
        valid_nonce(suffix)
            || suffix.split_once('-').is_some_and(|(millis, sequence)| {
                millis.len() == 13
                    && millis.bytes().all(|byte| byte.is_ascii_digit())
                    && (1..=20).contains(&sequence.len())
                    && sequence.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn is_reserved_run_artifact(name: &str) -> bool {
    matches!(name, SCHEMA_NAME | RESULT_NAME)
        || name.strip_prefix("item-photo.").is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "jpg"
                    | "jpeg"
                    | "png"
                    | "gif"
                    | "heic"
                    | "heif"
                    | "bmp"
                    | "tif"
                    | "tiff"
                    | "webp"
                    | "svg"
                    | "avif"
                    | "img"
            )
        })
}

fn nonce() -> AppResult<String> {
    let mut random = [0; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
    let mut value = String::with_capacity(random.len() * 2);
    for byte in random {
        write!(value, "{byte:02x}").expect("writing to a String is infallible");
    }
    Ok(value)
}

fn valid_nonce(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn pending_cleanup() {
    log_operation(
        LogLevel::Warn,
        "analysis.recovery",
        "A Codex scratch entry could not be cleaned",
        serde_json::json!({}),
    );
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::infra::MediaStorage;

    use super::*;

    const PNG: &[u8] = include_bytes!("../../../tests/fixtures/media/swatch.png");

    struct Fixture {
        root: PathBuf,
        scratch: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("wardrobe-analysis-test-{}", nonce().unwrap()));
            private_fs::create_dir_all(&root).unwrap();
            let scratch = root.join("codex");
            private_fs::create_dir_all(&scratch).unwrap();
            Self { root, scratch }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[tokio::test]
    async fn workspace_captures_image_and_cleans_known_artifacts_in_private_directory() {
        let fixture = Fixture::new();
        let storage = MediaStorage::new(fixture.root.clone());
        let mut upload = storage
            .begin_analysis(Some("../source.png"), None)
            .await
            .unwrap();
        upload.write_chunk(PNG).await.unwrap();
        let image = upload.finish().await.unwrap();
        let initial_image = image.path().to_owned();
        let workspace = AnalysisWorkspace::prepare(&fixture.scratch, image).unwrap();
        assert!(!initial_image.exists());
        assert_eq!(workspace.image_path().parent(), Some(workspace.path()));
        assert_eq!(fs::read(workspace.image_path()).unwrap(), PNG);
        assert_eq!(
            workspace.image_path().file_name().unwrap(),
            "item-photo.png"
        );
        assert_eq!(
            fs::metadata(workspace.path()).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(workspace.image_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        workspace.write_schema(b"{}").unwrap();
        private_fs::write_new(&workspace.result_path(), b"{}").unwrap();
        assert_eq!(workspace.read_result().unwrap(), "{}");
        let directory = workspace.path().to_owned();
        drop(workspace);
        assert!(!directory.exists());
    }

    #[test]
    fn readiness_probe_gets_an_empty_private_workspace_and_releases_it() {
        let fixture = Fixture::new();
        fs::remove_dir(&fixture.scratch).unwrap();
        let workspace = AnalysisWorkspace::prepare_readiness(&fixture.scratch).unwrap();
        let directory = workspace.path().to_owned();
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
        assert_eq!(
            fs::metadata(workspace.path()).unwrap().permissions().mode() & 0o777,
            0o700
        );
        drop(workspace);
        assert!(!directory.exists());
    }

    #[tokio::test]
    async fn result_reads_refuse_oversize_and_symlink_without_touching_target() {
        let fixture = Fixture::new();
        let storage = MediaStorage::new(fixture.root.clone());
        let mut image = storage.begin_analysis(None, None).await.unwrap();
        image.write_chunk(PNG).await.unwrap();
        let workspace =
            AnalysisWorkspace::prepare(&fixture.scratch, image.finish().await.unwrap()).unwrap();
        let result = workspace.result_path();
        private_fs::write_new(&result, &vec![b'a'; MAX_RESULT_BYTES]).unwrap();
        assert_eq!(workspace.read_result().unwrap().len(), MAX_RESULT_BYTES);
        fs::remove_file(&result).unwrap();
        private_fs::write_new(&result, &vec![b'a'; MAX_RESULT_BYTES + 1]).unwrap();
        assert!(matches!(
            workspace.read_result(),
            Err(AppError::Analysis(AnalysisError::Failed))
        ));
        fs::remove_file(&result).unwrap();
        let sentinel = fixture.root.join("outside-result.json");
        private_fs::write_new(&sentinel, b"preserve fixture").unwrap();
        symlink(&sentinel, &result).unwrap();
        assert!(matches!(
            workspace.read_result(),
            Err(AppError::Analysis(AnalysisError::Failed))
        ));
        let image_path = workspace.image_path().to_owned();
        drop(workspace);
        assert_eq!(fs::read(&sentinel).unwrap(), b"preserve fixture");
        assert!(fs::symlink_metadata(result).unwrap().is_symlink());
        assert!(!image_path.exists());
    }

    #[test]
    fn startup_recovers_owned_stages_and_legacy_runs_without_following_links() {
        let fixture = Fixture::new();
        let stem = "0123456789abcdef0123456789abcdef";
        let early_untyped = fixture.scratch.join(format!(".upload-{stem}"));
        let early_typed = early_untyped.with_extension("png");
        private_fs::write_new(&early_untyped, PNG).unwrap();
        fs::hard_link(&early_untyped, &early_typed).unwrap();
        let stale = fixture.scratch.join("analysis-1783977731819-4");
        private_fs::create_dir_all(&stale).unwrap();
        private_fs::write_new(&stale.join("item-photo.jpeg"), PNG).unwrap();
        private_fs::write_new(&stale.join(SCHEMA_NAME), b"{}").unwrap();
        private_fs::write_new(&stale.join(RESULT_NAME), b"{}").unwrap();

        let rogue = fixture.scratch.join("analysis-operator-data");
        private_fs::create_dir_all(&rogue).unwrap();
        private_fs::write_new(&rogue.join(SCHEMA_NAME), b"unrelated").unwrap();
        let outside = fixture.root.join("outside");
        private_fs::create_dir_all(&outside).unwrap();
        private_fs::write_new(&outside.join(RESULT_NAME), b"outside").unwrap();
        let linked_run = fixture
            .scratch
            .join("analysis-00000000000000000000000000000002");
        symlink(&outside, &linked_run).unwrap();
        let linked_stage = fixture
            .scratch
            .join(".upload-00000000000000000000000000000003.png");
        symlink(outside.join(RESULT_NAME), &linked_stage).unwrap();

        for _ in 0..2 {
            recover(&fixture.scratch).unwrap();
            assert!(!early_untyped.exists());
            assert!(!early_typed.exists());
            assert!(!stale.exists());
            assert_eq!(fs::read(rogue.join(SCHEMA_NAME)).unwrap(), b"unrelated");
            assert_eq!(fs::read(outside.join(RESULT_NAME)).unwrap(), b"outside");
            assert!(fs::symlink_metadata(&linked_run).unwrap().is_symlink());
            assert!(fs::symlink_metadata(&linked_stage).unwrap().is_symlink());
        }
    }

    #[test]
    fn startup_leaves_scratch_untouched_while_another_process_holds_the_lock() {
        let fixture = Fixture::new();
        let stale = fixture
            .scratch
            .join(".upload-00000000000000000000000000000004.png");
        private_fs::write_new(&stale, PNG).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "infra::codex_item_analyzer::workspace::tests::hold_analysis_lease_fixture",
            ])
            .env("MYWARDROBE_TEST_ANALYSIS_LEASE_FIXTURE", &fixture.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = fixture.root.join("lock-ready");
        let released = fixture.root.join("lock-release");
        let deadline = Instant::now() + Duration::from_secs(8);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let was_ready = ready.exists();
        let deferred = was_ready.then(|| recover(&fixture.scratch));
        let untouched = stale.exists();
        fs::write(released, []).unwrap();
        assert!(child.wait().unwrap().success());
        assert!(was_ready, "fixture should hold its shared lock");
        deferred.unwrap().unwrap();
        assert!(untouched);
        recover(&fixture.scratch).unwrap();
        assert!(!stale.exists());
    }

    #[test]
    fn startup_preserves_workspace_of_exec_child_after_its_supervisor_dies() {
        let fixture = Fixture::new();
        let mut supervisor = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "infra::codex_item_analyzer::workspace::tests::orphaned_analysis_fixture",
            ])
            .env("MYWARDROBE_TEST_ANALYSIS_ORPHAN_FIXTURE", &fixture.root)
            .env("MYWARDROBE_TEST_ANALYSIS_ORPHAN_ROLE", "supervisor")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let ready = fixture.root.join("orphan-ready");
        let was_ready = wait_for(|| ready.exists());
        supervisor.kill().unwrap();
        assert!(!supervisor.wait().unwrap().success());
        assert!(was_ready, "fixture should exec the child with its lease");

        let run = fixture
            .scratch
            .join(fs::read_to_string(fixture.root.join("orphan-directory")).unwrap());
        let recovery = recover(&fixture.scratch);
        let still_exists = run.join(SCHEMA_NAME).is_file();
        fs::write(fixture.root.join("orphan-release"), []).unwrap();
        recovery.unwrap();
        assert!(still_exists, "startup must skip the inherited lease");
        assert!(wait_for(|| {
            recover(&fixture.scratch).unwrap();
            !run.exists()
        }));
    }

    #[test]
    fn orphaned_analysis_fixture() {
        let Some(root) = std::env::var_os("MYWARDROBE_TEST_ANALYSIS_ORPHAN_FIXTURE") else {
            return;
        };
        let root = PathBuf::from(root);
        let released = root.join("orphan-release");
        if std::env::var("MYWARDROBE_TEST_ANALYSIS_ORPHAN_ROLE").as_deref() == Ok("child") {
            // Only the descriptor inherited by exec can retain this shared lock.
            fs::write(root.join("orphan-ready"), []).unwrap();
            assert!(wait_for(|| released.exists()));
            return;
        }

        let workspace = AnalysisWorkspace::prepare_readiness(&root.join("codex")).unwrap();
        workspace.write_schema(b"{}").unwrap();
        fs::write(
            root.join("orphan-directory"),
            workspace.path().file_name().unwrap().as_encoded_bytes(),
        )
        .unwrap();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "infra::codex_item_analyzer::workspace::tests::orphaned_analysis_fixture",
            ])
            .env("MYWARDROBE_TEST_ANALYSIS_ORPHAN_ROLE", "child");
        workspace.retain_lease_in(&mut command);
        assert!(command.status().unwrap().success());
    }

    fn wait_for(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !condition() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        true
    }

    #[test]
    fn hold_analysis_lease_fixture() {
        let Some(root) = std::env::var_os("MYWARDROBE_TEST_ANALYSIS_LEASE_FIXTURE") else {
            return;
        };
        let root = PathBuf::from(root);
        let _lease = stage_lease(&root.join("codex")).unwrap();
        fs::write(root.join("lock-ready"), []).unwrap();
        let limit = Instant::now() + Duration::from_secs(10);
        let released = root.join("lock-release");
        while !released.exists() && Instant::now() < limit {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            released.exists(),
            "parent should release the synthetic lease"
        );
    }
}
