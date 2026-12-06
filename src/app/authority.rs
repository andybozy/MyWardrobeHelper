use sqlx::{Connection, SqliteConnection};

use crate::db;
use crate::error::{AppError, AppResult};
use crate::infra::TrustedDeviceAuthority;

use super::AppLayout;

pub(super) async fn load(layout: &AppLayout) -> AppResult<TrustedDeviceAuthority> {
    let mut connection = db::open_connection(&layout.database_file).await?;
    // Serialize first use across independent server processes before opening the CA files.
    let mut transaction = connection
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| AppError::database("lock authority anchor", error))?;
    let fingerprint = read_pin(&mut transaction).await?;

    let enrolled_certificates = if fingerprint.is_none() {
        sqlx::query_scalar::<_, String>("SELECT certificate_pem FROM trusted_devices")
            .fetch_all(&mut *transaction)
            .await
            .map_err(|error| AppError::database("read enrolled device identities", error))?
    } else {
        Vec::new()
    };

    let root = layout.root.clone();
    let (authority, actual) = tokio::task::spawn_blocking(move || {
        TrustedDeviceAuthority::initialize(&root, fingerprint, &enrolled_certificates)
    })
    .await
    .map_err(|_| AppError::config("local authority initialization did not complete"))??;

    if fingerprint.is_none() {
        sqlx::query("INSERT INTO authority_anchor (slot, fingerprint_sha256) VALUES (1, ?)")
            .bind(actual.as_slice())
            .execute(&mut *transaction)
            .await
            .map_err(|error| AppError::database("persist authority anchor", error))?;
    }
    transaction
        .commit()
        .await
        .map_err(|error| AppError::database("commit authority anchor", error))?;
    Ok(authority)
}

pub(super) async fn read_pin(connection: &mut SqliteConnection) -> AppResult<Option<[u8; 32]>> {
    let stored: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT fingerprint_sha256 FROM authority_anchor WHERE slot = 1")
            .fetch_optional(connection)
            .await
            .map_err(|error| AppError::database("read authority anchor", error))?;
    stored
        .map(Vec::try_into)
        .transpose()
        .map_err(|_| AppError::config("invalid authority anchor in database"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;

    struct Fixture {
        root: PathBuf,
        layout: AppLayout,
    }

    impl Fixture {
        async fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "wardrobe-authority-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).expect("create isolated fixture");
            let layout = AppLayout::from_data_dir(root.join("data"));
            layout.init().await.unwrap();
            Self { root, layout }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[tokio::test]
    async fn authority_anchor_survives_restart_and_refuses_missing_or_replaced_ca() {
        let fixture = Fixture::new().await;
        let (first, second) = tokio::join!(load(&fixture.layout), load(&fixture.layout));
        let current = first.unwrap();
        let other_process = second.unwrap();
        let authority = current.issue_device_certificate("Fixture").unwrap();
        let authority_after_restart = other_process.issue_device_certificate("Other").unwrap();
        assert!(authority.ca_certificate_pem == authority_after_restart.ca_certificate_pem);

        fs::remove_file(&fixture.layout.ca_cert_file).unwrap();
        fs::remove_file(&fixture.layout.ca_key_file).unwrap();
        assert!(load(&fixture.layout).await.is_err());
        assert!(current.issue_device_certificate("Fixture").is_err());
        assert!(!fixture.layout.ca_key_file.exists());
        assert!(!fixture.layout.ca_cert_file.exists());

        let other = Fixture::new().await;
        load(&other.layout).await.unwrap();
        fs::copy(&other.layout.ca_cert_file, &fixture.layout.ca_cert_file).unwrap();
        fs::copy(&other.layout.ca_key_file, &fixture.layout.ca_key_file).unwrap();
        assert!(load(&fixture.layout).await.is_err());
        assert!(current.issue_device_certificate("Fixture").is_err());
    }

    #[tokio::test]
    async fn authority_anchor_adopts_existing_ca_only_when_it_matches_enrollments() {
        let fixture = Fixture::new().await;
        let legacy = TrustedDeviceAuthority::new(&fixture.layout.root)
            .issue_device_certificate("Fixture")
            .unwrap();
        let mut connection = db::open_connection(&fixture.layout.database_file)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO trusted_devices
                 (id, display_name, certificate_pem, certificate_fingerprint_sha256, status)
             VALUES ('fixtures-1', 'Fixture', ?, ?, 'active')",
        )
        .bind(&legacy.certificate_pem)
        .bind(&legacy.certificate_fingerprint_sha256)
        .execute(&mut connection)
        .await
        .unwrap();

        let original_cert = fs::read(&fixture.layout.ca_cert_file).unwrap();
        let original_key = fs::read(&fixture.layout.ca_key_file).unwrap();
        fs::remove_file(&fixture.layout.ca_cert_file).unwrap();
        fs::remove_file(&fixture.layout.ca_key_file).unwrap();
        assert!(load(&fixture.layout).await.is_err());
        assert!(!fixture.layout.ca_key_file.exists());

        let other = Fixture::new().await;
        load(&other.layout).await.unwrap();
        fs::copy(&other.layout.ca_cert_file, &fixture.layout.ca_cert_file).unwrap();
        fs::copy(&other.layout.ca_key_file, &fixture.layout.ca_key_file).unwrap();
        assert!(load(&fixture.layout).await.is_err());

        fs::write(&fixture.layout.ca_cert_file, original_cert).unwrap();
        fs::write(&fixture.layout.ca_key_file, original_key).unwrap();
        let current = load(&fixture.layout).await.unwrap();
        let replacement = current.issue_device_certificate("New fixture").unwrap();
        assert!(replacement.ca_certificate_pem == legacy.ca_certificate_pem);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn authority_anchor_requires_private_key_and_real_directories() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let fixture = Fixture::new().await;
        let current = load(&fixture.layout).await.unwrap();
        let key_original = fs::metadata(&fixture.layout.ca_key_file)
            .unwrap()
            .permissions();
        assert_eq!(key_original.mode() & 0o777, 0o600);
        fs::set_permissions(
            &fixture.layout.ca_key_file,
            fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert!(load(&fixture.layout).await.is_err());
        assert!(current.issue_device_certificate("Fixture").is_err());
        fs::set_permissions(&fixture.layout.ca_key_file, key_original).unwrap();
        fs::hard_link(&fixture.layout.ca_key_file, fixture.root.join("linked-key")).unwrap();
        assert!(current.issue_device_certificate("Fixture").is_err());
        fs::remove_file(fixture.root.join("linked-key")).unwrap();

        let moved = fixture.root.join("moved");
        fs::rename(&fixture.layout.certs_root, &moved).unwrap();
        symlink(moved, &fixture.layout.certs_root).unwrap();
        assert!(load(&fixture.layout).await.is_err());
        assert!(current.issue_device_certificate("Fixture").is_err());
    }
}
