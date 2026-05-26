use std::fs;
use std::path::{Path, PathBuf};

use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone)]
pub struct TrustedDeviceAuthority {
    certs_root: PathBuf,
    ca_cert_file: PathBuf,
    ca_key_file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssuedDeviceCertificate {
    pub certificate_pem: String,
    pub private_key_pem: String,
    pub certificate_fingerprint_sha256: String,
    pub ca_certificate_pem: String,
}

impl TrustedDeviceAuthority {
    pub fn new(root: impl AsRef<Path>) -> Self {
        let certs_root = root.as_ref().join("certs");
        Self {
            ca_cert_file: certs_root.join("ca-cert.pem"),
            ca_key_file: certs_root.join("ca-key.pem"),
            certs_root,
        }
    }

    pub fn issue_device_certificate(
        &self,
        display_name: &str,
    ) -> AppResult<IssuedDeviceCertificate> {
        fs::create_dir_all(&self.certs_root).map_err(|error| {
            AppError::io(
                format!(
                    "create certificates directory {}",
                    self.certs_root.display()
                ),
                error,
            )
        })?;

        let (ca_cert, ca_key_pem) = match (
            fs::read_to_string(&self.ca_cert_file),
            fs::read_to_string(&self.ca_key_file),
        ) {
            (Ok(cert_pem), Ok(key_pem)) => (cert_pem, key_pem),
            _ => self.generate_ca()?,
        };

        let ca_key = KeyPair::from_pem(&ca_key_pem)
            .map_err(|error| AppError::config(format!("parse CA private key PEM: {error}")))?;
        let ca_params = CertificateParams::from_ca_cert_pem(&ca_cert)
            .map_err(|error| AppError::config(format!("parse CA certificate PEM: {error}")))?;
        let ca_issuer = ca_params
            .self_signed(&ca_key)
            .map_err(|error| AppError::config(format!("rebuild CA issuer certificate: {error}")))?;

        let mut device_params = CertificateParams::default();
        device_params.distinguished_name = DistinguishedName::new();
        device_params
            .distinguished_name
            .push(DnType::CommonName, display_name);

        let device_key = KeyPair::generate().map_err(|error| {
            AppError::config(format!("generate device certificate keypair: {error}"))
        })?;
        let device_cert = device_params
            .signed_by(&device_key, &ca_issuer, &ca_key)
            .map_err(|error| AppError::config(format!("sign device certificate: {error}")))?;
        let certificate_pem = device_cert.pem();
        let private_key_pem = device_key.serialize_pem();
        let fingerprint = fingerprint_sha256(&certificate_pem);

        Ok(IssuedDeviceCertificate {
            certificate_pem,
            private_key_pem,
            certificate_fingerprint_sha256: fingerprint,
            ca_certificate_pem: ca_cert,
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

        fs::write(&self.ca_cert_file, &cert_pem).map_err(|error| {
            AppError::io(
                format!("write CA certificate {}", self.ca_cert_file.display()),
                error,
            )
        })?;
        fs::write(&self.ca_key_file, &key_pem).map_err(|error| {
            AppError::io(
                format!("write CA private key {}", self.ca_key_file.display()),
                error,
            )
        })?;

        Ok((cert_pem, key_pem))
    }
}

fn fingerprint_sha256(certificate_pem: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(certificate_pem.as_bytes());
    format!("{:x}", hasher.finalize())
}
