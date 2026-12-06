use sqlx::Connection;

use crate::config::AppConfig;
use crate::db;
use crate::error::{AppError, AppResult};
use crate::infra::TrustedDeviceAuthority;

use super::{AppLayout, authority, lock_offline};

enum Change {
    Repair,
    Restore([u8; 32]),
}

pub async fn repair_legacy_ca(config: &AppConfig, expected_public_sha256: &str) -> AppResult<()> {
    change_authority(
        config,
        parse_fingerprint(expected_public_sha256)?,
        Change::Repair,
    )
    .await
}

pub async fn restore_legacy_ca(
    config: &AppConfig,
    expected_current: &str,
    expected_previous: &str,
) -> AppResult<()> {
    change_authority(
        config,
        parse_fingerprint(expected_current)?,
        Change::Restore(parse_fingerprint(expected_previous)?),
    )
    .await
}

async fn change_authority(config: &AppConfig, expected: [u8; 32], change: Change) -> AppResult<()> {
    if !cfg!(unix) {
        return Err(AppError::config(
            "legacy CA recovery requires Unix storage permissions",
        ));
    }
    let layout = AppLayout::from_data_dir(config.data_dir.clone());
    layout.require_initialized()?;
    let _exclusive_runtime = lock_offline(config)?;
    let mut connection = db::open_connection(&layout.database_file).await?;
    let mut transaction = connection
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|error| AppError::database("lock authority for recovery", error))?;
    let current = authority::read_pin(&mut transaction)
        .await?
        .ok_or_else(|| {
            AppError::config(
                "read and record the existing CA first with `mywardrobehelper operator trust`",
            )
        })?;
    if current != expected {
        return Err(AppError::invalid_argument(
            "current CA fingerprint does not match the recorded authority",
        ));
    }
    let reason = match change {
        Change::Repair => "authority-repaired",
        Change::Restore(_) => "authority-restored",
    };

    let selected = tokio::task::spawn_blocking(move || match change {
        Change::Repair => TrustedDeviceAuthority::prepare_legacy_repair(&layout.root, expected),
        Change::Restore(previous) => {
            TrustedDeviceAuthority::validate_ca_restore(&layout.root, expected, previous)
        }
    })
    .await
    .map_err(|_| AppError::config("CA recovery did not complete"))??;

    let switched = sqlx::query(
        "UPDATE authority_anchor SET fingerprint_sha256 = ?
         WHERE slot = 1 AND fingerprint_sha256 = ?",
    )
    .bind(selected.as_slice())
    .bind(expected.as_slice())
    .execute(&mut *transaction)
    .await
    .map_err(|error| AppError::database("select validated CA generation", error))?;
    if switched.rows_affected() != 1 {
        return Err(AppError::config("the active CA changed during recovery"));
    }

    for (statement, context) in [
        (
            "UPDATE pairing_approvals SET status = 'expired' WHERE status = 'pending'",
            "retire pairing approvals after CA recovery",
        ),
        (
            "DELETE FROM device_challenges",
            "retire challenges after CA recovery",
        ),
        (
            "UPDATE trusted_devices SET status = 'repair_required' WHERE status = 'active'",
            "retire device trust after CA recovery",
        ),
    ] {
        sqlx::query(statement)
            .execute(&mut *transaction)
            .await
            .map_err(|error| AppError::database(context, error))?;
    }
    sqlx::query(
        "UPDATE device_sessions
         SET status = 'closed', ended_at = CURRENT_TIMESTAMP, end_reason = ?
         WHERE status = 'active'",
    )
    .bind(reason)
    .execute(&mut *transaction)
    .await
    .map_err(|error| AppError::database("retire sessions after CA recovery", error))?;
    transaction
        .commit()
        .await
        .map_err(|error| AppError::database("commit CA recovery", error))
}

fn parse_fingerprint(value: &str) -> AppResult<[u8; 32]> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(AppError::invalid_argument(
            "expected the public CA SHA-256 fingerprint as 64 hex digits",
        ));
    }
    let mut fingerprint = [0; 32];
    for (index, byte) in fingerprint.iter_mut().enumerate() {
        let start = 2 * index;
        *byte = u8::from_str_radix(&value[start..start + 2], 16)
            .expect("validated hexadecimal digit pair");
    }
    Ok(fingerprint)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use rcgen::{BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, KeyPair};
    use sha2::{Digest, Sha256};

    use crate::app::lock_runtime;
    use crate::infra::{LogLevel, private_fs};

    use super::*;

    struct Fixture {
        root: PathBuf,
        config: AppConfig,
        layout: AppLayout,
    }

    impl Fixture {
        async fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "wardrobe-legacy-ca-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).expect("create isolated CA fixture");
            let config = AppConfig {
                host: crate::config::DEFAULT_HOST.into(),
                port: crate::config::DEFAULT_PORT,
                data_dir: root.join("data"),
                log_level: LogLevel::Info,
            };
            let layout = AppLayout::from_data_dir(config.data_dir.clone());
            layout.init().await.unwrap();
            Self {
                root,
                config,
                layout,
            }
        }

        async fn install_legacy_ca(&self) -> String {
            // Match the root certificate generated by the v3 server, including its absent KeyUsage.
            let mut params = CertificateParams::default();
            params.distinguished_name = DistinguishedName::new();
            params
                .distinguished_name
                .push(DnType::CommonName, "MyWardrobeHelper Local CA");
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            let key = KeyPair::generate().unwrap();
            let certificate = params.self_signed(&key).unwrap();
            private_fs::write_new(&self.layout.ca_cert_file, certificate.pem().as_bytes()).unwrap();
            private_fs::write_new(&self.layout.ca_key_file, key.serialize_pem().as_bytes())
                .unwrap();
            let ca = authority::load(&self.layout).await.unwrap();
            let pin = format!("{:x}", Sha256::digest(certificate.der().as_ref()));
            assert!(ca.public_ca_der().unwrap().as_slice() == certificate.der().as_ref());
            assert!(!has_ca_signing_usage(certificate.der().as_ref()));
            pin
        }

        async fn seed_sessions(&self, id: &str) {
            let authority = authority::load(&self.layout).await.unwrap();
            let enrollment = authority
                .issue_device_certificate("Synthetic device")
                .unwrap();
            let mut db = db::open_connection(&self.layout.database_file)
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO trusted_devices
                     (id, display_name, certificate_pem, certificate_fingerprint_sha256, status)
                 VALUES (?, 'Synthetic device', ?, ?, 'active')",
            )
            .bind(id)
            .bind(enrollment.certificate_pem)
            .bind(enrollment.certificate_fingerprint_sha256)
            .execute(&mut db)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO pairing_approvals (id, pairing_code, status, expires_at)
                 VALUES (?, ?, 'pending', datetime('now', '+5 minutes'))",
            )
            .bind(id)
            .bind(format!("digest-approval-{id}"))
            .execute(&mut db)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO device_challenges (device_id, challenge_sha256, expires_at)
                 VALUES (?, 'fixture-digest', unixepoch() + 60)",
            )
            .bind(id)
            .execute(&mut db)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO device_sessions
                     (id, device_id, session_token_sha256, status, transport_kind, expires_at)
                 VALUES (?, ?, ?, 'active', 'https', datetime('now', '+90 seconds'))",
            )
            .bind(id)
            .bind(id)
            .bind(format!("digest-session-{id}"))
            .execute(&mut db)
            .await
            .unwrap();
        }

        async fn active_pin(&self) -> String {
            let authority = authority::load(&self.layout).await.unwrap();
            format!("{:x}", Sha256::digest(authority.public_ca_der().unwrap()))
        }

        async fn assert_retired(&self, id: &str, reason: &str) {
            let mut db = db::open_connection(&self.layout.database_file)
                .await
                .unwrap();
            let state: (String, String, String, i64, String) = sqlx::query_as(
                "SELECT trusted_devices.status, device_sessions.status, device_sessions.end_reason,
                        (SELECT COUNT(*) FROM device_challenges WHERE device_id = trusted_devices.id),
                        pairing_approvals.status
                 FROM trusted_devices JOIN device_sessions ON trusted_devices.id = device_sessions.device_id
                 JOIN pairing_approvals ON trusted_devices.id = pairing_approvals.id
                 WHERE trusted_devices.id = ?",
            ).bind(id).fetch_one(&mut db).await.unwrap();
            assert_eq!(
                state,
                (
                    "repair_required".into(),
                    "closed".into(),
                    reason.into(),
                    0,
                    "expired".into()
                )
            );
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn has_ca_signing_usage(der: &[u8]) -> bool {
        let (_, certificate) = x509_parser::parse_x509_certificate(der).unwrap();
        certificate
            .key_usage()
            .unwrap()
            .is_some_and(|ext| ext.value.key_cert_sign())
    }

    #[tokio::test]
    async fn legacy_ca_recovers_and_restores_without_reviving_credentials_or_touching_media() {
        let fixture = Fixture::new().await;
        let old_pin = fixture.install_legacy_ca().await;
        fixture.seed_sessions("before").await;
        let old_cert = fs::read(&fixture.layout.ca_cert_file).unwrap();
        let old_key = fs::read(&fixture.layout.ca_key_file).unwrap();
        let media = fixture.layout.item_media_root.join("synthetic.jpg");
        private_fs::write_new(&media, b"synthetic fixture bytes").unwrap();
        let mut db = db::open_connection(&fixture.layout.database_file)
            .await
            .unwrap();
        sqlx::query("INSERT INTO items (id, name) VALUES ('fixture-item', 'Fixture coat')")
            .execute(&mut db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO item_media (id, item_id, media_kind, relative_file_path)
             VALUES ('fixture-media', 'fixture-item', 'image', 'items/synthetic.jpg')",
        )
        .execute(&mut db)
        .await
        .unwrap();
        drop(db);

        repair_legacy_ca(&fixture.config, &old_pin).await.unwrap();
        let new_pin = fixture.active_pin().await;
        assert_ne!(new_pin, old_pin);
        let current = authority::load(&fixture.layout).await.unwrap();
        assert!(has_ca_signing_usage(&current.public_ca_der().unwrap()));
        fixture.assert_retired("before", "authority-repaired").await;
        let generation = fixture.layout.certs_root.join("generations").join(&new_pin);
        assert_eq!(
            fs::metadata(&generation).unwrap().permissions().mode() & 0o777,
            0o700
        );
        for name in ["ca-cert.pem", "ca-key.pem", "previous-fingerprint"] {
            assert_eq!(
                fs::metadata(generation.join(name))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        assert!(fs::read(&fixture.layout.ca_cert_file).unwrap() == old_cert);
        assert!(fs::read(&fixture.layout.ca_key_file).unwrap() == old_key);

        fixture.seed_sessions("after").await;
        assert!(
            restore_legacy_ca(&fixture.config, &new_pin, &"1".repeat(64))
                .await
                .is_err()
        );
        assert_eq!(fixture.active_pin().await, new_pin);
        restore_legacy_ca(&fixture.config, &new_pin, &old_pin)
            .await
            .unwrap();
        assert_eq!(fixture.active_pin().await, old_pin);
        fixture.assert_retired("before", "authority-repaired").await;
        fixture.assert_retired("after", "authority-restored").await;

        let mut db = db::open_connection(&fixture.layout.database_file)
            .await
            .unwrap();
        let stored_media: String = sqlx::query_scalar(
            "SELECT name FROM items JOIN item_media ON item_media.item_id = items.id
             WHERE item_media.id = 'fixture-media'",
        )
        .fetch_one(&mut db)
        .await
        .unwrap();
        assert_eq!(stored_media, "Fixture coat");
        assert_eq!(fs::read(media).unwrap(), b"synthetic fixture bytes");
    }

    #[tokio::test]
    async fn legacy_ca_repair_requires_matching_pin_and_offline_legacy_authority() {
        let fixture = Fixture::new().await;
        let pin = fixture.install_legacy_ca().await;
        assert!(repair_legacy_ca(&fixture.config, "invalid").await.is_err());
        assert!(
            repair_legacy_ca(&fixture.config, &"0".repeat(64))
                .await
                .is_err()
        );
        let runtime = lock_runtime(&fixture.config).unwrap();
        assert!(repair_legacy_ca(&fixture.config, &pin).await.is_err());
        drop(runtime);
        assert!(!fixture.layout.certs_root.join("generations").exists());

        let healthy = Fixture::new().await;
        let healthy_pin = healthy.active_pin().await;
        assert!(
            repair_legacy_ca(&healthy.config, &healthy_pin)
                .await
                .is_err()
        );
        assert_eq!(healthy.active_pin().await, healthy_pin);
        assert!(!healthy.layout.certs_root.join("generations").exists());
    }

    #[tokio::test]
    async fn legacy_ca_disk_failure_keeps_the_original_selection() {
        let fixture = Fixture::new().await;
        let old_pin = fixture.install_legacy_ca().await;
        let obstruction = fixture.layout.certs_root.join("generations");
        private_fs::write_new(&obstruction, b"synthetic directory obstruction").unwrap();
        assert!(repair_legacy_ca(&fixture.config, &old_pin).await.is_err());
        let mut connection = db::open_connection(&fixture.layout.database_file)
            .await
            .unwrap();
        let retained = authority::read_pin(&mut connection).await.unwrap();
        assert_eq!(retained, Some(parse_fingerprint(&old_pin).unwrap()));
        assert_eq!(fixture.active_pin().await, old_pin);
        fs::remove_file(obstruction).unwrap();
    }

    #[tokio::test]
    async fn legacy_ca_failed_activation_retains_previous_pin_and_active_rows() {
        let fixture = Fixture::new().await;
        let old_pin = fixture.install_legacy_ca().await;
        fixture.seed_sessions("before").await;
        let mut db = db::open_connection(&fixture.layout.database_file)
            .await
            .unwrap();
        sqlx::query(
            "CREATE TRIGGER fixture_fail_recovery BEFORE UPDATE ON trusted_devices
             BEGIN SELECT RAISE(ABORT, 'fixture recovery failure'); END",
        )
        .execute(&mut db)
        .await
        .unwrap();
        assert!(repair_legacy_ca(&fixture.config, &old_pin).await.is_err());
        assert_eq!(fixture.active_pin().await, old_pin);
        let statuses: (String, String, String, i64) = sqlx::query_as(
            "SELECT trusted_devices.status, device_sessions.status, pairing_approvals.status,
                    (SELECT COUNT(*) FROM device_challenges)
             FROM trusted_devices, device_sessions, pairing_approvals",
        )
        .fetch_one(&mut db)
        .await
        .unwrap();
        assert_eq!(
            statuses,
            ("active".into(), "active".into(), "pending".into(), 1)
        );
        sqlx::query("DROP TRIGGER fixture_fail_recovery")
            .execute(&mut db)
            .await
            .unwrap();
        repair_legacy_ca(&fixture.config, &old_pin).await.unwrap();
        assert_ne!(fixture.active_pin().await, old_pin);
    }
}
