use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use x509_parser::prelude::X509Certificate;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct TrustedDeviceAuthority {
    certs_root: PathBuf,
    ca_cert_file: PathBuf,
    ca_key_file: PathBuf,
    expected_fingerprint: Option<[u8; 32]>,
}

struct Issuer {
    public_pem: String,
    certificate: rcgen::Certificate,
    key: KeyPair,
    fingerprint: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedDeviceCertificate {
    pub certificate_pem: String,
    pub private_key_pem: String,
    pub certificate_fingerprint_sha256: String,
    pub ca_certificate_pem: String,
}

impl TrustedDeviceAuthority {
    #[cfg(test)]
    pub(crate) fn new(root: impl AsRef<Path>) -> Self {
        Self::at_root(root.as_ref(), None)
    }

    fn at_root(root: &Path, fingerprint: Option<[u8; 32]>) -> Self {
        let certs_root = root.join("certs");
        Self {
            ca_cert_file: certs_root.join("ca-cert.pem"),
            ca_key_file: certs_root.join("ca-key.pem"),
            certs_root,
            expected_fingerprint: fingerprint,
        }
    }

    pub(crate) fn ensure_directory(root: &Path) -> AppResult<()> {
        let root_metadata = fs::symlink_metadata(root)
            .map_err(|error| AppError::io("inspect configured data directory", error))?;
        validate_metadata(&root_metadata, true, 0o022).map_err(|error| {
            AppError::io(
                "data directory must be owned and writable only by the operator",
                error,
            )
        })?;

        let certs = root.join("certs");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&certs) {
            Ok(()) => (),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
            Err(error) => return Err(AppError::io("create local authority directory", error)),
        }
        let metadata = fs::symlink_metadata(&certs)
            .map_err(|error| AppError::io("inspect local authority directory", error))?;
        validate_metadata(&metadata, true, 0o077).map_err(|error| {
            AppError::io(
                "local authority directory requires operator ownership and mode 0700",
                error,
            )
        })
    }

    pub(crate) fn initialize(
        root: &Path,
        expected_fingerprint: Option<[u8; 32]>,
        enrolled_certificates: &[String],
    ) -> AppResult<(Self, [u8; 32])> {
        let mut authority = Self::at_root(root, expected_fingerprint);
        let issuer = authority.issuer(enrolled_certificates)?;
        authority.expected_fingerprint = Some(issuer.fingerprint);
        Ok((authority, issuer.fingerprint))
    }

    pub fn issue_device_certificate(
        &self,
        display_name: &str,
    ) -> AppResult<IssuedDeviceCertificate> {
        let issuer = self.issuer(&[])?;
        let mut device_params = CertificateParams::default();
        device_params.distinguished_name = DistinguishedName::new();
        device_params
            .distinguished_name
            .push(DnType::CommonName, display_name);

        let device_key = KeyPair::generate().map_err(|error| {
            AppError::config(format!("generate device certificate keypair: {error}"))
        })?;
        let device_cert = device_params
            .signed_by(&device_key, &issuer.certificate, &issuer.key)
            .map_err(|error| AppError::config(format!("sign device certificate: {error}")))?;
        let certificate_pem = device_cert.pem();
        let private_key_pem = device_key.serialize_pem();
        let fingerprint = fingerprint_sha256(&certificate_pem);

        Ok(IssuedDeviceCertificate {
            certificate_pem,
            private_key_pem,
            certificate_fingerprint_sha256: fingerprint,
            ca_certificate_pem: issuer.public_pem,
        })
    }

    fn issuer(&self, enrolled_certificates: &[String]) -> AppResult<Issuer> {
        let root = self
            .certs_root
            .parent()
            .expect("certificate directory has a parent");
        Self::ensure_directory(root)?;
        let lock = private_options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.certs_root.join(".authority.lock"))
            .map_err(|error| AppError::io("open local authority lock", error))?;
        check_file(&lock, true)
            .map_err(|error| AppError::io("validate local authority lock", error))?;
        lock.lock()
            .map_err(|error| AppError::io("lock local authority initialization", error))?;

        let (public_pem, private) = match (
            read_pem(&self.ca_cert_file, false),
            read_pem(&self.ca_key_file, true),
        ) {
            (Ok(public), Ok(private)) => (public, private),
            (Err(a), Err(b))
                if a.kind() == ErrorKind::NotFound
                    && b.kind() == ErrorKind::NotFound
                    && self.expected_fingerprint.is_none()
                    && enrolled_certificates.is_empty() =>
            {
                self.generate_ca()?
            }
            (_, Err(error)) if error.kind() == ErrorKind::PermissionDenied => {
                return Err(AppError::io(
                    "local CA private key requires operator ownership and mode 0600",
                    error,
                ));
            }
            _ => {
                return Err(AppError::config(
                    "local authority is missing, incomplete or unreadable; restore its matching certificate and key from backup",
                ));
            }
        };
        let key = KeyPair::from_pem(&private)
            .map_err(|_| AppError::config("invalid local CA private key"))?;
        let (_, pem) = x509_parser::pem::parse_x509_pem(public_pem.as_bytes())
            .map_err(|_| AppError::config("invalid local CA PEM"))?;
        let fingerprint = Sha256::digest(&pem.contents).into();
        if self
            .expected_fingerprint
            .is_some_and(|expected| expected != fingerprint)
        {
            return Err(AppError::config(
                "local CA differs from the recorded authority; restore its matching certificate and key from backup",
            ));
        }
        let (_, cert) = x509_parser::parse_x509_certificate(&pem.contents)
            .map_err(|_| AppError::config("invalid local CA certificate"))?;
        if cert.public_key().subject_public_key.data.as_ref() != key.public_key_raw()
            || !cert.is_ca()
            || !verify_ecdsa_signature(&cert, key.public_key_raw())
        {
            return Err(AppError::config(
                "local CA certificate and private key do not form a matching authority",
            ));
        }
        for enrolled in enrolled_certificates {
            if !signed_by_ca(enrolled, &cert) {
                return Err(AppError::config(
                    "local CA cannot verify the enrolled device certificates; restore the original authority",
                ));
            }
        }
        let certificate = CertificateParams::from_ca_cert_pem(&public_pem)
            .and_then(|params| params.self_signed(&key))
            .map_err(|_| AppError::config("invalid local CA issuer"))?;
        Ok(Issuer {
            public_pem,
            certificate,
            key,
            fingerprint,
        })
    }

    fn generate_ca(&self) -> AppResult<(String, String)> {
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, "MyWardrobeHelper Local CA");
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);

        let ca_key = KeyPair::generate()
            .map_err(|error| AppError::config(format!("generate CA keypair: {error}")))?;
        let ca_cert = params
            .self_signed(&ca_key)
            .map_err(|error| AppError::config(format!("generate CA certificate: {error}")))?;
        let cert_pem = ca_cert.pem();
        let key_pem = ca_key.serialize_pem();

        write_new_pem(&self.ca_key_file, &key_pem)?;
        write_new_pem(&self.ca_cert_file, &cert_pem)?;

        Ok((cert_pem, key_pem))
    }
}

fn private_options() -> OpenOptions {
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

fn validate_metadata(
    metadata: &fs::Metadata,
    directory: bool,
    forbidden_mode: u32,
) -> io::Result<()> {
    let correct_type = if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    };
    if !correct_type {
        return Err(io::Error::other("expected a regular file or directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or failure mode.
        let operator = unsafe { libc::geteuid() };
        if metadata.uid() != operator
            || metadata.mode() & forbidden_mode != 0
            || (!directory && forbidden_mode == 0o177 && metadata.nlink() != 1)
        {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "unsafe file ownership, permissions or links",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = forbidden_mode;
    Ok(())
}

fn check_file(file: &fs::File, private: bool) -> io::Result<()> {
    validate_metadata(
        &file.metadata()?,
        false,
        if private { 0o177 } else { 0o022 },
    )
}

fn read_pem(path: &Path, private: bool) -> io::Result<String> {
    #[cfg(not(unix))]
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other("expected a regular PEM file"));
    }
    let file = private_options().read(true).open(path)?;
    check_file(&file, private)?;
    let mut pem = String::new();
    file.take(64 * 1024).read_to_string(&mut pem)?;
    Ok(pem)
}

fn signed_by_ca(certificate_pem: &str, ca: &X509Certificate<'_>) -> bool {
    let Ok((_, pem)) = x509_parser::pem::parse_x509_pem(certificate_pem.as_bytes()) else {
        return false;
    };
    let Ok((_, cert)) = x509_parser::parse_x509_certificate(&pem.contents) else {
        return false;
    };
    cert.issuer() == ca.subject()
        && verify_ecdsa_signature(&cert, ca.public_key().subject_public_key.data.as_ref())
}

fn verify_ecdsa_signature(cert: &X509Certificate<'_>, key: &[u8]) -> bool {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key)
        .verify(
            cert.tbs_certificate.as_ref(),
            cert.signature_value.data.as_ref(),
        )
        .is_ok()
}

fn write_new_pem(path: &Path, pem: &str) -> AppResult<()> {
    let mut file = private_options()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| AppError::io("create private CA material", error))?;
    file.write_all(pem.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::io("persist local CA material", error))
}

fn fingerprint_sha256(certificate_pem: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(certificate_pem.as_bytes());
    format!("{:x}", hasher.finalize())
}
