use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use mywardrobehelper::api::PairingRateLimit;
use mywardrobehelper::app::{AppContext, init_app, open_context};
use mywardrobehelper::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
use mywardrobehelper::domain::{
    CompletePairingInput, DeviceSessionLease, NewPairingApproval, OpenDeviceSessionRequest,
};
use mywardrobehelper::infra::LogLevel;
use mywardrobehelper::web::external_device_router;
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
use serde_json::Value;
use tower::ServiceExt;

pub fn fixture_command(executable: impl AsRef<OsStr>, working_dir: &Path) -> Command {
    let mut command = Command::new(executable);
    command.env_clear().current_dir(working_dir);
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
}

pub struct Sandbox(PathBuf);

impl Sandbox {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "mwh-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub async fn context(&self) -> AppContext {
        let config = AppConfig {
            host: DEFAULT_HOST.into(),
            port: DEFAULT_PORT,
            data_dir: self.path().join("data"),
            log_level: LogLevel::Warn,
        };
        init_app(&config).await.unwrap();
        open_context(config).await.unwrap()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub struct Rest {
    pub router: Router,
    pub lease: DeviceSessionLease,
}

impl Rest {
    pub async fn new(context: AppContext) -> Self {
        let service = &context.service;
        let approval = service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: None,
            })
            .await
            .unwrap();
        let device = service
            .complete_pairing(CompletePairingInput {
                pairing_code: approval.pairing_code,
                display_name: "Authenticated transport fixture".into(),
            })
            .await
            .unwrap();
        let device_id = device.device.id;
        let challenge = service
            .issue_session_challenge(&device_id)
            .await
            .unwrap()
            .challenge;
        let (_, pem) = x509_parser::pem::parse_x509_pem(device.private_key_pem.as_bytes())
            .expect("fixture key is PEM");
        let random = SystemRandom::new();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pem.contents, &random)
            .expect("fixture key is valid P-256");
        let payload = format!("MyWardrobeHelper/v1/session\n{device_id}\n{challenge}");
        let signature = key.sign(&random, payload.as_bytes()).unwrap();
        let mut signature_der_hex = String::new();
        for byte in signature.as_ref() {
            write!(signature_der_hex, "{byte:02x}").unwrap();
        }
        let lease = service
            .open_device_session(OpenDeviceSessionRequest {
                device_id,
                challenge,
                signature_der_hex,
                transport_kind: "https".into(),
                transport_address: None,
            })
            .await
            .unwrap();

        Self {
            router: external_device_router(context, PairingRateLimit::default()),
            lease,
        }
    }

    pub fn request(&self, method: &str, path: &str) -> axum::http::request::Builder {
        let peer: SocketAddr = ([127, 0, 0, 1], 12345).into();
        Request::builder()
            .method(method)
            .uri(path)
            .extension(ConnectInfo(peer))
            .header(
                header::AUTHORIZATION,
                format!("Bearer {}", self.lease.session_token),
            )
    }

    pub async fn exchange(&self, method: &str, path: &str, body: Value) -> Response {
        self.router
            .clone()
            .oneshot(
                self.request(method, &format!("/api/v1{path}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    pub async fn json(&self, method: &str, path: &str, body: Value, status: StatusCode) -> Value {
        let response = self.exchange(method, path, body).await;
        assert_eq!(response.status(), status, "{method} {path}");
        let request_id = response.headers()["x-request-id"].clone();
        let response = to_bytes(response.into_body(), 65_536).await.unwrap();
        let value: Value = serde_json::from_slice(&response).unwrap();
        if status.is_client_error() {
            assert_eq!(value["error"]["request_id"], request_id.to_str().unwrap());
        }
        value
    }
}
