use std::collections::HashSet;
#[cfg(unix)]
use std::fs::Metadata;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult, io_error_path};
use crate::infra::private_fs;

use super::{MediaStorage, validate_relative_path};

const STAGE_PREFIX: &str = ".upload-";
const PUBLISHED_PREFIX: &str = "media-";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    pub(super) fn from_file(file: &File, private: bool) -> io::Result<Self> {
        Self::inspect(file, private).map(|(identity, _)| identity)
    }

    fn inspect(file: &File, private: bool) -> io::Result<(Self, u64)> {
        #[cfg(unix)]
        {
            Self::inspect_metadata(&file.metadata()?, private)
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
                GetFileInformationByHandle,
            };

            let _ = private;
            let mut raw = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
            // SAFETY: file owns the live handle and raw points to writable memory
            // of the size and alignment required by GetFileInformationByHandle.
            if unsafe { GetFileInformationByHandle(file.as_raw_handle(), raw.as_mut_ptr()) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: GetFileInformationByHandle reports that it filled the struct.
            let info = unsafe { raw.assume_init() };
            if info.nNumberOfLinks == 0 {
                return Err(io::Error::from(ErrorKind::NotFound));
            }
            if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
                != 0
                || !(1..=2).contains(&info.nNumberOfLinks)
            {
                return Err(io::Error::other(
                    "expected a regular media file with managed links",
                ));
            }
            Ok((
                Self {
                    device: u64::from(info.dwVolumeSerialNumber),
                    inode: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
                },
                u64::from(info.nNumberOfLinks),
            ))
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = (file, private);
            Err(io::Error::new(
                ErrorKind::Unsupported,
                "media inode identity is unavailable",
            ))
        }
    }

    #[cfg(unix)]
    fn inspect_metadata(metadata: &Metadata, private: bool) -> io::Result<(Self, u64)> {
        use std::os::unix::fs::MetadataExt;

        if metadata.nlink() == 0 {
            return Err(io::Error::from(ErrorKind::NotFound));
        }
        if !metadata.is_file() || !(1..=2).contains(&metadata.nlink()) {
            return Err(io::Error::other(
                "expected a regular media file with managed links",
            ));
        }
        let forbidden = if private { 0o177 } else { 0o022 };
        // SAFETY: geteuid has no arguments or failure mode.
        if metadata.uid() != unsafe { libc::geteuid() } || metadata.mode() & forbidden != 0 {
            return Err(io::Error::from(ErrorKind::PermissionDenied));
        }
        Ok((
            Self {
                device: metadata.dev(),
                inode: metadata.ino(),
            },
            metadata.nlink(),
        ))
    }

    pub(super) fn at(path: &Path, private: bool) -> io::Result<Self> {
        Self::at_info(path, private).map(|(identity, _)| identity)
    }

    pub(super) fn at_info(path: &Path, private: bool) -> io::Result<(Self, u64)> {
        #[cfg(unix)]
        {
            Self::inspect_metadata(&fs::symlink_metadata(path)?, private)
        }
        #[cfg(not(unix))]
        {
            Self::inspect(&open_media_read(path)?, private)
        }
    }
}

fn nonfollowing_options() -> fs::OpenOptions {
    let options = private_fs::open_options();
    #[cfg(windows)]
    let options = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

        let mut options = options;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        options
    };
    options
}

fn open_media_read(path: &Path) -> io::Result<File> {
    nonfollowing_options().read(true).open(path)
}

impl MediaStorage {
    fn recovery_lock_file(&self) -> AppResult<File> {
        self.prepare_media_root()?;
        let path = self.data_dir.join("media/.recovery.lock");
        let file = nonfollowing_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_error_path("open media recovery lock", &path))?;
        private_fs::check_file_handle(&file)
            .and_then(|()| private_fs::ensure_private_file_metadata(&path))
            .map_err(io_error_path("validate private media recovery lock", &path))?;
        #[cfg(windows)]
        if Identity::inspect(&file, true)
            .map_err(io_error_path("verify media recovery lock handle", &path))?
            .1
            != 1
        {
            return Err(AppError::config(
                "media recovery lock has an unexpected hard link",
            ));
        }
        Ok(file)
    }

    pub(crate) async fn media_write_guard(&self) -> AppResult<File> {
        loop {
            let file = self.recovery_lock_file()?;
            match file.try_lock_shared() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) => (),
                Err(TryLockError::Error(error)) => {
                    return Err(AppError::io("acquire shared media recovery lock", error));
                }
            }
            drop(file);
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    pub(crate) fn try_media_recovery(&self) -> AppResult<Option<File>> {
        let file = self.recovery_lock_file()?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => {
                Err(AppError::io("acquire exclusive media recovery lock", error))
            }
        }
    }

    pub(crate) fn reconcile_publication(
        &self,
        item_id: &str,
        stage_path: &str,
        final_path: &str,
        has_reference: bool,
    ) -> AppResult<()> {
        let (stage, stage_name) = self.owned_item_path(item_id, stage_path)?;
        let (destination, destination_name) = self.owned_item_path(item_id, final_path)?;
        let stage_stem = stage_name
            .strip_prefix(STAGE_PREFIX)
            .filter(|stem| managed_stem(stem));
        if stage_stem.is_none() || published_stem(destination_name) != stage_stem {
            return Err(AppError::config(
                "media publication paths do not identify the same managed stage",
            ));
        }
        if !self.recovery_parents_exist(&stage)? {
            if has_reference {
                return Err(AppError::config(
                    "a committed media publication has lost its directory",
                ));
            }
            return Ok(());
        }
        let stage = self.data_dir.join(stage);
        let destination = self.data_dir.join(destination);
        let stage_identity = optional_identity(&stage, true)?;
        let final_identity = optional_identity(&destination, false)?;

        if has_reference {
            match (stage_identity, final_identity) {
                (Some(stage_id), Some(final_id)) if stage_id == final_id => (),
                (None, Some(_)) => return Ok(()),
                // Restore a committed path from its retained witness. hard_link
                // fails rather than overwriting a concurrently created name.
                (Some(_), None) => {
                    fs::hard_link(&stage, &destination).map_err(io_error_path(
                        "restore committed media publication",
                        &destination,
                    ))?;
                    sync_parent(&destination)?;
                }
                (_, Some(_)) => {
                    return Err(AppError::config(
                        "a committed media publication has a different file at its destination",
                    ));
                }
                _ => {
                    return Err(AppError::config(
                        "a committed media publication has no file or witness",
                    ));
                }
            }
        } else if let Some(final_id) = final_identity {
            if Some(final_id) != stage_identity {
                return Err(AppError::config(
                    "an unreferenced media destination has no matching publication witness",
                ));
            }
            remove_identified(&destination, final_id, false)?;
            // Keep the witness until removal of the final name is durable.
            sync_parent(&destination)?;
        }

        if let Some(identity) = stage_identity {
            remove_identified(&stage, identity, true)?;
            sync_parent(&stage)?;
        }
        Ok(())
    }

    pub(crate) fn queued_media_identity(
        &self,
        item_id: &str,
        relative_path: &str,
    ) -> AppResult<Option<String>> {
        let (relative, filename) = self.owned_item_path(item_id, relative_path)?;
        if filename.starts_with('.') {
            return Err(AppError::config(
                "queued media removal points to private staging",
            ));
        }
        if !self.recovery_parents_exist(&relative)? {
            return Ok(None);
        }
        let path = self.data_dir.join(relative);
        Ok(optional_removal_evidence(&path)?.map(|evidence| evidence.fingerprint))
    }

    pub(crate) fn remove_queued_media(
        &self,
        item_id: &str,
        relative_path: &str,
        expected_identity: Option<&str>,
    ) -> AppResult<()> {
        let (relative, filename) = self.owned_item_path(item_id, relative_path)?;
        if filename.starts_with('.') {
            return Err(AppError::config(
                "queued media removal points to private staging",
            ));
        }
        if !self.recovery_parents_exist(&relative)? {
            return Ok(());
        }
        let path = self.data_dir.join(relative);
        let Some(evidence) = optional_removal_evidence(&path)? else {
            return Ok(());
        };
        if expected_identity != Some(evidence.fingerprint.as_str()) {
            return Err(AppError::config(
                "queued media path no longer has the recorded file identity",
            ));
        }
        if evidence.links != 1
            && !published_stem(filename).is_some_and(|stem| {
                Identity::at(&path.with_file_name(format!("{STAGE_PREFIX}{stem}")), true)
                    .is_ok_and(|witness| witness == evidence.identity)
            })
        {
            return Err(AppError::config(
                "queued media has an unrecognized additional hard link",
            ));
        }
        remove_identified(&path, evidence.identity, false)?;
        sync_parent(&path)?;
        Ok(())
    }

    pub(crate) fn media_reference_may_alias(
        &self,
        queued_path: &str,
        candidate_path: &str,
        expected_identity: Option<&str>,
    ) -> AppResult<bool> {
        let Some(expected) = expected_identity.and_then(removal_identity) else {
            return Ok(false);
        };
        let Ok(candidate) = validate_relative_path(candidate_path) else {
            return Ok(false);
        };
        let mut components = candidate.components();
        use std::path::Component::Normal;
        if components.next() != Some(Normal("media".as_ref()))
            || components.next() != Some(Normal("items".as_ref()))
            || !matches!(components.next(), Some(Normal(_)))
            || !matches!(components.next(), Some(Normal(name)) if !name.to_string_lossy().starts_with('.'))
            || components.next().is_some()
        {
            return Ok(false);
        }
        let ambiguous_name =
            !candidate_path.is_ascii() && Path::new(queued_path).parent() == candidate.parent();
        match self.recovery_parents_exist(&candidate) {
            Ok(true) => (),
            Ok(false) => return Ok(ambiguous_name),
            Err(_) => return Ok(ambiguous_name),
        }
        match Identity::at(&self.data_dir.join(candidate), false) {
            Ok(observed) => Ok(observed == expected),
            Err(_) => Ok(ambiguous_name),
        }
    }

    pub(crate) fn remove_abandoned_stages(&self, exclude: &HashSet<String>) -> AppResult<()> {
        let media = self.data_dir.join("media");
        if self.recovery_parents_exist(Path::new("media/.recovery"))? {
            for entry in fs::read_dir(&media)
                .map_err(io_error_path("inspect media caption stages", &media))?
            {
                let entry =
                    entry.map_err(io_error_path("read private caption stage entry", &media))?;
                if !entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix(".caption-"))
                    .is_some_and(managed_stem)
                {
                    continue;
                }
                let path = entry.path();
                if let Ok((identity, 1)) = Identity::at_info(&path, true) {
                    remove_identified(&path, identity, true)?;
                    sync_parent(&path)?;
                }
            }
        }
        let root = self.data_dir.join("media/items");
        if !self.recovery_parents_exist(Path::new("media/items/.recovery"))? {
            return Ok(());
        }
        for item in fs::read_dir(&root).map_err(io_error_path(
            "inspect item media storage for recovery",
            &root,
        ))? {
            let item = item.map_err(io_error_path("read item media recovery entry", &root))?;
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let directory = item.path();
            if private_fs::ensure_directory(&directory).is_err() {
                continue;
            }
            for entry in fs::read_dir(&directory)
                .map_err(io_error_path("inspect private media stages", &directory))?
            {
                let entry =
                    entry.map_err(io_error_path("read private media stage entry", &directory))?;
                let filename = entry.file_name();
                let Some(stem) = filename
                    .to_str()
                    .and_then(|name| name.strip_prefix(STAGE_PREFIX))
                    .filter(|stem| managed_stem(stem))
                else {
                    continue;
                };
                if exclude.contains(&format!("media/items/{name}/{STAGE_PREFIX}{stem}")) {
                    continue;
                }
                let path = entry.path();
                // Broken symlinks, foreign ownership/modes and extra hard links
                // are outside the managed stage namespace.
                let Ok((identity, links)) = Identity::at_info(&path, true) else {
                    continue;
                };
                if links != 1 && !has_published_witness(&path, stem, identity) {
                    continue;
                }
                remove_identified(&path, identity, true)?;
                sync_parent(&path)?;
            }
        }
        Ok(())
    }

    fn owned_item_path<'a>(&self, item_id: &str, path: &'a str) -> AppResult<(PathBuf, &'a str)> {
        self.item_directory(item_id)?;
        let parent = format!("media/items/{item_id}/");
        let filename = path
            .strip_prefix(&parent)
            .filter(|name| {
                !name.is_empty() && !name.contains(['/', '\\']) && !matches!(*name, "." | "..")
            })
            .ok_or_else(|| AppError::config("media recovery path does not belong to its item"))?;
        if filename.chars().any(char::is_control) {
            return Err(AppError::config("invalid managed media recovery filename"));
        }
        Ok((validate_relative_path(path)?, filename))
    }

    fn recovery_parents_exist(&self, path: &Path) -> AppResult<bool> {
        match self.check_media_parents(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            Err(error) => Err(AppError::io("check private media recovery parents", error)),
        }
    }
}

struct RemovalEvidence {
    identity: Identity,
    links: u64,
    fingerprint: String,
}

fn optional_removal_evidence(path: &Path) -> AppResult<Option<RemovalEvidence>> {
    let capture = || -> io::Result<RemovalEvidence> {
        let file = open_media_read(path)?;
        let (identity, links) = Identity::inspect(&file, false)?;
        let metadata = file.metadata()?;
        let generation = removal_generation(&metadata)?;
        let modified = timestamp_stamp(metadata.modified()?);
        Ok(RemovalEvidence {
            identity,
            links,
            fingerprint: format!(
                "{:016x}:{:016x}:{generation}:{modified}:{}",
                identity.device,
                identity.inode,
                metadata.len()
            ),
        })
    };
    match capture() {
        Ok(evidence) => Ok(Some(evidence)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error_path("capture managed media identity", path)(error)),
    }
}

fn removal_generation(metadata: &fs::Metadata) -> io::Result<String> {
    if let Ok(created) = metadata.created() {
        return Ok(format!("created:{}", timestamp_stamp(created)));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Some filesystems lack birthtime. A modification to inode metadata
        // then conservatively invalidates the queued deletion identity.
        Ok(format!(
            "changed:{}:{}",
            metadata.ctime(),
            metadata.ctime_nsec()
        ))
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(format!("created-windows:{}", metadata.creation_time()))
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::new(
        ErrorKind::Unsupported,
        "media inode generation is unavailable",
    ))
}

fn timestamp_stamp(time: std::time::SystemTime) -> String {
    match time.duration_since(std::time::UNIX_EPOCH) {
        Ok(duration) => format!("{:x}", duration.as_nanos()),
        Err(error) => format!("-{:x}", error.duration().as_nanos()),
    }
}

fn removal_identity(fingerprint: &str) -> Option<Identity> {
    let mut fields = fingerprint.splitn(3, ':');
    Some(Identity {
        device: u64::from_str_radix(fields.next()?, 16).ok()?,
        inode: u64::from_str_radix(fields.next()?, 16).ok()?,
    })
}

fn optional_identity(path: &Path, private: bool) -> AppResult<Option<Identity>> {
    match Identity::at(path, private) {
        Ok(identity) => Ok(Some(identity)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error_path("check media file identity", path)(error)),
    }
}

pub(super) fn remove_identified(path: &Path, identity: Identity, private: bool) -> AppResult<()> {
    match optional_identity(path, private)? {
        Some(observed) if observed == identity => {
            fs::remove_file(path).map_err(io_error_path("unlink managed media file", path))?;
        }
        Some(_) => {
            return Err(AppError::config(
                "managed media changed ownership before removal",
            ));
        }
        None => (),
    }
    Ok(())
}

pub(super) fn sync_parent(path: &Path) -> AppResult<()> {
    #[cfg(unix)]
    if let Some(directory) = path.parent() {
        use std::os::unix::fs::OpenOptionsExt;

        let mut options = private_fs::open_options();
        options
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY);
        let result = private_fs::ensure_directory(directory)
            .and_then(|()| options.open(directory))
            .and_then(|file| file.sync_all());
        result.map_err(io_error_path(
            "synchronize managed media directory",
            directory,
        ))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn managed_stem(stem: &str) -> bool {
    stem.len() == 32
        && stem
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn published_stem(name: &str) -> Option<&str> {
    let (stem, extension) = name.strip_prefix(PUBLISHED_PREFIX)?.split_once('.')?;
    (managed_stem(stem) && matches!(extension, "jpg" | "png" | "heic" | "heif" | "mp4" | "mov"))
        .then_some(stem)
}

fn has_published_witness(stage: &Path, stem: &str, identity: Identity) -> bool {
    ["jpg", "png", "heic", "heif", "mp4", "mov"]
        .into_iter()
        .any(|extension| {
            let candidate = stage.with_file_name(format!("{PUBLISHED_PREFIX}{stem}.{extension}"));
            Identity::at(&candidate, false).is_ok_and(|observed| observed == identity)
        })
}

pub(super) fn open_with_publication_witness(path: &Path) -> io::Result<File> {
    #[cfg(not(any(unix, windows)))]
    return private_fs::open_read(path);

    #[cfg(any(unix, windows))]
    {
        let file = open_media_read(path)?;
        let (identity, links) = Identity::inspect(&file, false)?;
        if links == 1 {
            return Ok(file);
        }
        let stem = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(published_stem);
        let Some(stem) = stem else {
            return Err(io::Error::other(
                "media file has an unrecognized additional hard link",
            ));
        };
        Identity::inspect(&file, true)?;
        let witness = path.with_file_name(format!("{STAGE_PREFIX}{stem}"));
        // A concurrent commit can remove the witness immediately before this
        // open. In that case the already opened file has only one link.
        if Identity::at(&witness, true).is_ok_and(|observed| observed == identity)
            || Identity::inspect(&file, false).is_ok_and(|(_, links)| links == 1)
        {
            return Ok(file);
        }
        Err(io::Error::other(
            "media file does not match its publication witness",
        ))
    }
}
