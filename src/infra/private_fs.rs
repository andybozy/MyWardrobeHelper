use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::Path;

pub(crate) fn create_dir_all(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    ensure_directory(path)
}

pub(crate) fn ensure_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    require_directory(&metadata)?;
    require_owner(&metadata, 0o022)
}

pub(crate) fn open_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    options
}

pub(crate) fn check_file_handle(file: &File) -> io::Result<()> {
    let metadata = file.metadata()?;
    require_regular_file(&metadata)?;
    require_owner(&metadata, 0o022)
}

pub(crate) fn open_read(path: &Path) -> io::Result<File> {
    #[cfg(not(unix))]
    require_regular_file(&fs::symlink_metadata(path)?)?;
    let file = open_options().read(true).open(path)?;
    check_file_handle(&file)?;
    Ok(file)
}

pub(crate) fn ensure_file(path: &Path) -> io::Result<()> {
    open_read(path).map(drop)
}

pub(crate) fn ensure_private_file_metadata(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    require_regular_file(&metadata)?;
    require_owner(&metadata, 0o177)
}

pub(crate) fn write_new(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = open_options().write(true).create_new(true).open(path)?;
    if let Err(error) = file.write_all(contents) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

fn require_directory(metadata: &Metadata) -> io::Result<()> {
    if !metadata.is_dir() {
        return Err(io::Error::other("expected a real directory"));
    }
    Ok(())
}

fn require_regular_file(metadata: &Metadata) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match metadata.nlink() {
            0 => {
                return Err(io::Error::new(
                    ErrorKind::NotFound,
                    "file was removed while opening",
                ));
            }
            1 => (),
            _ => return Err(io::Error::other("expected a regular file with one link")),
        }
    }
    if !metadata.is_file() {
        return Err(io::Error::other("expected a regular file"));
    }
    Ok(())
}

fn require_owner(metadata: &Metadata, forbidden: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or failure mode.
        let operator = unsafe { libc::geteuid() };
        if metadata.uid() != operator || metadata.mode() & forbidden != 0 {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "path must be operator owned with private access",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = (metadata, forbidden, ErrorKind::PermissionDenied);
    Ok(())
}

#[cfg(unix)]
pub(crate) fn inspect_mode(
    path: &Path,
    directory: bool,
    repair: bool,
) -> io::Result<Option<(u32, u32)>> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};

    let path_metadata = fs::symlink_metadata(path)?;
    validate_mode_target(&path_metadata, directory)?;
    let expected = if directory { 0o700 } else { 0o600 };
    let observed = path_metadata.mode() & 0o7777;
    // A diagnostic may run inside the server alongside SQLite connections.
    // Opening and closing a raw database descriptor would release their POSIX locks.
    if !repair || observed == expected {
        return Ok((observed != expected).then_some((observed, expected)));
    }

    let mut options = open_options();
    if directory {
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_DIRECTORY);
    }
    let file = options.read(true).open(path)?;
    let metadata = file.metadata()?;
    validate_mode_target(&metadata, directory)?;
    let previous = metadata.mode() & 0o7777;
    if previous == expected {
        return Ok(None);
    }
    file.set_permissions(fs::Permissions::from_mode(expected))?;
    Ok(Some((previous, expected)))
}

#[cfg(unix)]
fn validate_mode_target(metadata: &Metadata, directory: bool) -> io::Result<()> {
    if directory {
        require_directory(metadata)?;
    } else {
        require_regular_file(metadata)?;
    }
    require_owner(metadata, 0)
}
