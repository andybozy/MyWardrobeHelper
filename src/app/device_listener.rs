use std::net::{Ipv6Addr, SocketAddr};
use std::time::Duration;

use axum::Router;
use axum_server::Handle;
use axum_server::tls_rustls::{RustlsAcceptor, RustlsConfig};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::api::PairingRateLimit;
use crate::error::{AppError, AppResult};
use crate::infra::TrustedDeviceAuthority;
use crate::web;

use super::{AppContext, AppLayout, authority, shutdown};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
const FIRST_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const LEAF_ROTATION_INTERVAL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub(crate) async fn serve(
    context: AppContext,
    pairing: PairingRateLimit,
    address: SocketAddr,
    tls_name: String,
    signal: shutdown::Shutdown,
) -> AppResult<()> {
    // Load and validate the certificate before opening the external socket.
    let authority = authority::load(&context.layout).await?;
    let tls = tls_config(&authority, &tls_name, OffsetDateTime::now_utc()).await?;
    let router = web::external_device_router(context, pairing);
    let handle = Handle::new();
    let accept = serve_tls(address, tls.clone(), handle.clone(), router);
    tokio::pin!(accept);
    let bound = handle.listening();
    tokio::pin!(bound);
    let mut announced = false;
    let shutdown = shutdown::wait(signal);
    tokio::pin!(shutdown);
    let mut rotate = tokio::time::interval_at(
        tokio::time::Instant::now() + LEAF_ROTATION_INTERVAL,
        LEAF_ROTATION_INTERVAL,
    );
    rotate.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            result = &mut accept => return result,
            bound_address = &mut bound, if !announced => {
                announced = true;
                if let Some(bound_address) = bound_address {
                    println!("Device API: {}", device_url(&tls_name, bound_address.port()));
                }
            }
            _ = &mut shutdown => {
                handle.graceful_shutdown(Some(Duration::from_secs(5)));
                return accept.await;
            }
            _ = rotate.tick() => {
                if let Err(error) = reload_tls_config(&tls, &authority, &tls_name).await {
                    handle.shutdown();
                    let _ = accept.await;
                    return Err(error);
                }
            }
        }
    }
}

fn device_url(name: &str, port: u16) -> String {
    if name.parse::<Ipv6Addr>().is_ok() {
        format!("https://[{name}]:{port}")
    } else {
        format!("https://{name}:{port}")
    }
}

pub(crate) async fn public_ca(layout: &AppLayout) -> AppResult<(Vec<u8>, String)> {
    let authority = authority::load(layout).await?;
    tokio::task::spawn_blocking(move || {
        let der = authority.public_ca_der()?;
        let fingerprint = format!("{:x}", Sha256::digest(&der));
        Ok((der, fingerprint))
    })
    .await
    .map_err(|_| AppError::config("local CA certificate could not be loaded"))?
}

async fn tls_config(
    authority: &TrustedDeviceAuthority,
    tls_name: &str,
    now: OffsetDateTime,
) -> AppResult<RustlsConfig> {
    let authority = authority.clone();
    let tls_name = tls_name.to_owned();
    let certificate =
        tokio::task::spawn_blocking(move || authority.issue_server_certificate(&tls_name, now))
            .await
            .map_err(|_| AppError::config("TLS certificate initialization did not complete"))??;
    RustlsConfig::from_der(certificate.chain, certificate.private_key)
        .await
        .map_err(|error| AppError::io("configure the device TLS listener", error))
}

async fn reload_tls_config(
    tls: &RustlsConfig,
    authority: &TrustedDeviceAuthority,
    tls_name: &str,
) -> AppResult<()> {
    let authority = authority.clone();
    let tls_name = tls_name.to_owned();
    let certificate = tokio::task::spawn_blocking(move || {
        authority.issue_server_certificate(&tls_name, OffsetDateTime::now_utc())
    })
    .await
    .map_err(|_| AppError::config("TLS certificate renewal did not complete"))??;
    tls.reload_from_der(certificate.chain, certificate.private_key)
        .await
        .map_err(|error| AppError::io("renew the device TLS listener certificate", error))
}

async fn serve_tls(
    address: SocketAddr,
    tls: RustlsConfig,
    handle: Handle<SocketAddr>,
    router: Router,
) -> AppResult<()> {
    axum_server::bind(address)
        .acceptor(RustlsAcceptor::new(tls).handshake_timeout(HANDSHAKE_TIMEOUT))
        .first_request_timeout(FIRST_REQUEST_TIMEOUT)
        .handle(handle)
        .serve(router.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .map_err(|error| AppError::io("serve the HTTPS device listener", error))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::extract::ConnectInfo;
    use axum::routing::get;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio_rustls::TlsConnector;
    use tokio_rustls::client::TlsStream;
    use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
    use tokio_rustls::rustls::{ClientConfig, RootCertStore};

    use super::*;

    struct Fixture {
        root: PathBuf,
        layout: AppLayout,
    }

    impl Fixture {
        async fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "wardrobe-https-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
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

    async fn tls_connect(
        address: SocketAddr,
        ca: Vec<u8>,
        name: &str,
    ) -> io::Result<TlsStream<TcpStream>> {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(ca)).unwrap();
        let config = ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let peer = TcpStream::connect(address).await?;
        TlsConnector::from(Arc::new(config))
            .connect(ServerName::try_from(name).unwrap().to_owned(), peer)
            .await
    }

    #[test]
    fn tls_device_listener_advertises_actual_port_and_configured_identity() {
        assert_eq!(
            device_url("wardrobe.local", 8789),
            "https://wardrobe.local:8789"
        );
        assert_eq!(
            device_url("2001:db8::1", 8789),
            "https://[2001:db8::1]:8789"
        );
    }

    #[tokio::test]
    async fn tls_device_listener_uses_pinned_ca_and_reports_actual_peer() {
        let fixture = Fixture::new().await;
        let other_fixture = Fixture::new().await;
        let (ca, fingerprint) = public_ca(&fixture.layout).await.unwrap();
        let (other_ca, _) = public_ca(&other_fixture.layout).await.unwrap();
        assert_eq!(fingerprint, format!("{:x}", Sha256::digest(&ca)));
        let (_, root) = x509_parser::parse_x509_certificate(&ca).unwrap();
        assert!(root.key_usage().unwrap().unwrap().value.key_cert_sign());

        let authority = authority::load(&fixture.layout).await.unwrap();
        let tls = tls_config(&authority, "127.0.0.1", OffsetDateTime::now_utc())
            .await
            .unwrap();
        let router = Router::new().route(
            "/health",
            get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.ip().to_string() }),
        );
        let handle = Handle::new();
        let server = tokio::spawn(serve_tls(
            SocketAddr::from(([127, 0, 0, 1], 0)),
            tls.clone(),
            handle.clone(),
            router,
        ));
        let address = handle.listening().await.unwrap();

        let mut conn = tls_connect(address, ca.clone(), "127.0.0.1").await.unwrap();
        let chain = conn.get_ref().1.peer_certificates().unwrap();
        assert_eq!(chain.len(), 2);
        assert!(chain[1].as_ref() == ca.as_slice());
        let initial_leaf = chain[0].as_ref().to_vec();
        let (_, cert) = x509_parser::parse_x509_certificate(&initial_leaf).unwrap();
        let validity = cert.validity();
        assert_eq!(
            validity.not_after.timestamp() - validity.not_before.timestamp(),
            30 * 24 * 60 * 60 + 5 * 60
        );
        assert!(cert.key_usage().unwrap().unwrap().value.digital_signature());
        assert!(
            cert.extended_key_usage()
                .unwrap()
                .unwrap()
                .value
                .server_auth
        );
        conn.write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        conn.read_to_end(&mut response).await.unwrap();
        let response = String::from_utf8(response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(response.ends_with("127.0.0.1"));
        assert!(
            tls_connect(address, ca.clone(), "wrong.local")
                .await
                .is_err()
        );
        assert!(tls_connect(address, other_ca, "127.0.0.1").await.is_err());

        reload_tls_config(&tls, &authority, "127.0.0.1")
            .await
            .unwrap();
        let rotated = tls_connect(address, ca, "127.0.0.1").await.unwrap();
        let rotated_chain = rotated.get_ref().1.peer_certificates().unwrap();
        assert!(rotated_chain[0].as_ref() != initial_leaf.as_slice());
        handle.shutdown();
        server.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn tls_device_listener_rejects_expired_leaf_and_invalid_names() {
        let fixture = Fixture::new().await;
        let (ca, _) = public_ca(&fixture.layout).await.unwrap();
        let authority = authority::load(&fixture.layout).await.unwrap();
        for name in [
            "",
            "*.wardrobe.local",
            "wardrobe.local:443",
            "bad name",
            "0.0.0.0",
            "224.1.1.1",
            "wardrobe.123",
        ] {
            assert!(
                tls_config(&authority, name, OffsetDateTime::now_utc())
                    .await
                    .is_err()
            );
        }

        let tls = tls_config(
            &authority,
            "wardrobe.local",
            OffsetDateTime::now_utc() - time::Duration::days(31),
        )
        .await
        .unwrap();
        let handle = Handle::new();
        let server = tokio::spawn(serve_tls(
            SocketAddr::from(([127, 0, 0, 1], 0)),
            tls.clone(),
            handle.clone(),
            Router::new(),
        ));
        let address = handle.listening().await.unwrap();
        assert!(
            tls_connect(address, ca.clone(), "wardrobe.local")
                .await
                .is_err()
        );
        reload_tls_config(&tls, &authority, "wardrobe.local")
            .await
            .unwrap();
        assert!(tls_connect(address, ca, "wardrobe.local").await.is_ok());
        handle.shutdown();
        server.await.unwrap().unwrap();
    }
}
