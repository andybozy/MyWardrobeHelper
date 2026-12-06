use std::io;
use std::path::Path;
use std::time::Duration;

use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::time::timeout;

use crate::error::{AppError, AppResult, io_error};

const PROTOCOL: &[u8; 8] = b"MWH-MCP1";
const NONCE_LEN: usize = 32;
const TAG_LEN: usize = 32;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) async fn authenticate_server(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    key: &hmac::Key,
    port: u16,
) -> AppResult<()> {
    handshake_timeout(async {
        let client_nonce = random_bytes::<NONCE_LEN>()?;
        let mut hello = [0; PROTOCOL.len() + NONCE_LEN];
        hello[..PROTOCOL.len()].copy_from_slice(PROTOCOL);
        hello[PROTOCOL.len()..].copy_from_slice(&client_nonce);
        stream.write_all(&hello).await?;

        let mut reply = [0; NONCE_LEN + TAG_LEN];
        stream.read_exact(&mut reply).await?;
        let (server_nonce, server_tag) = reply.split_at(NONCE_LEN);
        verify_tag(key, port, b's', &client_nonce, server_nonce, server_tag)?;

        let client_tag = hmac::sign(key, &transcript(port, b'c', &client_nonce, server_nonce));
        stream.write_all(client_tag.as_ref()).await?;

        let mut accepted = [0; TAG_LEN];
        stream.read_exact(&mut accepted).await?;
        verify_tag(key, port, b'a', &client_nonce, server_nonce, &accepted)
    })
    .await
}

pub(super) async fn authenticate_client(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    key: &hmac::Key,
    port: u16,
) -> AppResult<()> {
    handshake_timeout(async {
        let mut hello = [0; PROTOCOL.len() + NONCE_LEN];
        stream.read_exact(&mut hello).await?;
        let (version, client_nonce) = hello.split_at(PROTOCOL.len());
        if version != PROTOCOL {
            return Err(invalid_proof());
        }

        let server_nonce = random_bytes::<NONCE_LEN>()?;
        let server_tag = hmac::sign(key, &transcript(port, b's', client_nonce, &server_nonce));
        let mut reply = [0; NONCE_LEN + TAG_LEN];
        reply[..NONCE_LEN].copy_from_slice(&server_nonce);
        reply[NONCE_LEN..].copy_from_slice(server_tag.as_ref());
        stream.write_all(&reply).await?;

        let mut client_tag = [0; TAG_LEN];
        stream.read_exact(&mut client_tag).await?;
        verify_tag(key, port, b'c', client_nonce, &server_nonce, &client_tag)?;

        let accepted = hmac::sign(key, &transcript(port, b'a', client_nonce, &server_nonce));
        stream.write_all(accepted.as_ref()).await
    })
    .await
}

async fn handshake_timeout(work: impl Future<Output = io::Result<()>>) -> AppResult<()> {
    timeout(HANDSHAKE_TIMEOUT, work)
        .await
        .map_err(|_| AppError::config("MCP bridge authentication timed out"))?
        .map_err(io_error("authenticate MCP bridge"))
}

fn transcript(
    port: u16,
    role: u8,
    client_nonce: &[u8],
    server_nonce: &[u8],
) -> [u8; PROTOCOL.len() + 3 + 2 * NONCE_LEN] {
    let mut bytes = [0; PROTOCOL.len() + 3 + 2 * NONCE_LEN];
    bytes[..PROTOCOL.len()].copy_from_slice(PROTOCOL);
    bytes[PROTOCOL.len()..PROTOCOL.len() + 2].copy_from_slice(&port.to_be_bytes());
    bytes[PROTOCOL.len() + 2] = role;
    bytes[PROTOCOL.len() + 3..PROTOCOL.len() + 3 + NONCE_LEN].copy_from_slice(client_nonce);
    bytes[PROTOCOL.len() + 3 + NONCE_LEN..].copy_from_slice(server_nonce);
    bytes
}

fn verify_tag(
    key: &hmac::Key,
    port: u16,
    role: u8,
    client_nonce: &[u8],
    server_nonce: &[u8],
    tag: &[u8],
) -> io::Result<()> {
    hmac::verify(
        key,
        &transcript(port, role, client_nonce, server_nonce),
        tag,
    )
    .map_err(|_| invalid_proof())
}

fn invalid_proof() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "MCP bridge proof rejected")
}

fn random_bytes<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("system randomness unavailable"))?;
    Ok(bytes)
}

pub(super) fn load_key(data_dir: &Path, create: bool) -> AppResult<hmac::Key> {
    let bytes =
        credential::read(data_dir, create).map_err(io_error("load MCP bridge credential"))?;
    Ok(hmac::Key::new(hmac::HMAC_SHA256, &bytes))
}

#[cfg(unix)]
mod credential {
    use std::fs::{self, DirBuilder, Metadata, OpenOptions};
    use std::io::{self, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    use std::path::Path;

    use super::random_bytes;

    const DIRECTORY: &str = "mcp-bridge";
    const CREDENTIAL: &str = "credential";
    const KEY_LEN: usize = 32;

    pub(super) fn read(data_dir: &Path, create: bool) -> io::Result<[u8; KEY_LEN]> {
        // SAFETY: geteuid has no arguments or failure mode.
        let uid = unsafe { libc::geteuid() };
        let root = fs::symlink_metadata(data_dir)?;
        if !root.is_dir() || root.uid() != uid || root.mode() & 0o022 != 0 {
            return Err(permissions(
                "MCP data directory must be owned and writable only by the operator",
            ));
        }

        let directory = data_dir.join(DIRECTORY);
        if create {
            match DirBuilder::new().mode(0o700).create(&directory) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
        let metadata = fs::symlink_metadata(&directory)?;
        if !metadata.is_dir() || !has_mode(&metadata, uid, 0o700) {
            return Err(permissions(
                "MCP bridge directory must be operator-owned with mode 0700",
            ));
        }

        let path = directory.join(CREDENTIAL);
        match open_key(&path, uid) {
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                publish_key(&directory, &path)?;
                open_key(&path, uid)
            }
            result => result,
        }
    }

    fn open_key(path: &Path, uid: u32) -> io::Result<[u8; KEY_LEN]> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || !has_mode(&metadata, uid, 0o600)
            || metadata.len() != KEY_LEN as u64
        {
            return Err(permissions(
                "MCP bridge credential must be a 32-byte operator-owned file with mode 0600",
            ));
        }
        let mut bytes = [0; KEY_LEN];
        file.take(KEY_LEN as u64).read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn publish_key(directory: &Path, path: &Path) -> io::Result<()> {
        let name: String = random_bytes::<16>()?
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let staging = directory.join(format!(".credential-{name}"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staging)?;
        let published = (|| {
            file.write_all(&random_bytes::<KEY_LEN>()?)?;
            file.sync_all()?;
            // Publish a complete key without replacing a key created by another process.
            match fs::hard_link(&staging, path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
                Err(error) => Err(error),
            }
        })();
        let cleanup = fs::remove_file(staging);
        published.and(cleanup)
    }

    fn has_mode(metadata: &Metadata, uid: u32, mode: u32) -> bool {
        metadata.uid() == uid && metadata.mode() & 0o777 == mode
    }

    fn permissions(message: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::PermissionDenied, message)
    }
}

#[cfg(not(unix))]
mod credential {
    use std::{io, path::Path};

    pub(super) fn read(_data_dir: &Path, _create: bool) -> io::Result<[u8; 32]> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "MCP TCP bridge requires Unix credential permissions; use mcp serve over STDIO",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    const PORT: u16 = 18788;

    #[tokio::test]
    async fn bridge_both_endpoints_authenticate_with_the_same_key() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]);
        let (mut client, mut server) = duplex(128);

        let (client_result, server_result) = tokio::join!(
            authenticate_server(&mut client, &key, PORT),
            authenticate_client(&mut server, &key, PORT),
        );
        assert!(client_result.is_ok());
        assert!(server_result.is_ok());
    }

    #[tokio::test]
    async fn bridge_rejects_different_keys_and_listener_ports() {
        for (server_material, server_port) in [([2; 32], PORT), ([1; 32], PORT + 1)] {
            let client_key = hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]);
            let server_key = hmac::Key::new(hmac::HMAC_SHA256, &server_material);
            let (mut client, mut server) = duplex(128);

            let (client_result, server_result) = tokio::join!(
                async move { authenticate_server(&mut client, &client_key, PORT).await },
                async move { authenticate_client(&mut server, &server_key, server_port).await },
            );
            assert!(client_result.is_err());
            assert!(server_result.is_err());
        }
    }

    #[tokio::test]
    async fn bridge_rejects_incomplete_hello() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &[1; 32]);
        let (mut client, mut server) = duplex(128);
        client.write_all(PROTOCOL).await.unwrap();
        client.shutdown().await.unwrap();

        assert!(authenticate_client(&mut server, &key, PORT).await.is_err());
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::fs::{self, DirBuilder, Permissions};
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
        use std::path::PathBuf;
        use std::sync::Barrier;
        use std::thread;

        struct Sandbox(PathBuf);

        impl Sandbox {
            fn new() -> Self {
                let suffix = u64::from_ne_bytes(random_bytes().unwrap());
                let root = std::env::temp_dir().join(format!(
                    "mwh-mcp-bridge-{}-{suffix:016x}",
                    std::process::id()
                ));
                DirBuilder::new().mode(0o700).create(&root).unwrap();
                Self(root)
            }
        }

        impl Drop for Sandbox {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn bridge_key_is_private_and_initialized_once_concurrently() {
            let sandbox = Sandbox::new();
            assert!(load_key(&sandbox.0, false).is_err());
            let start = Barrier::new(8);
            thread::scope(|scope| {
                let workers: Vec<_> = (0..8)
                    .map(|_| {
                        scope.spawn(|| {
                            start.wait();
                            let key = load_key(&sandbox.0, true).unwrap();
                            hmac::sign(&key, b"fixture")
                        })
                    })
                    .collect();
                let key = load_key(&sandbox.0, true).unwrap();
                for worker in workers {
                    let tag = worker.join().unwrap();
                    assert!(hmac::verify(&key, b"fixture", tag.as_ref()).is_ok());
                }
            });
            let directory = sandbox.0.join("mcp-bridge");
            let entries = fs::read_dir(&directory)
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(
                fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
                0o700
            );
            assert_eq!(
                entries[0].metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        #[test]
        fn bridge_key_refuses_permissive_modes_and_symlinks() {
            let sandbox = Sandbox::new();
            load_key(&sandbox.0, true).unwrap();
            let key = sandbox.0.join("mcp-bridge/credential");
            fs::set_permissions(&key, Permissions::from_mode(0o644)).unwrap();
            assert!(load_key(&sandbox.0, false).is_err());
            fs::set_permissions(&key, Permissions::from_mode(0o600)).unwrap();
            let renamed = sandbox.0.join("fixture-credential");
            fs::rename(&key, &renamed).unwrap();
            symlink(renamed, &key).unwrap();
            assert!(load_key(&sandbox.0, true).is_err());
        }
    }
}
