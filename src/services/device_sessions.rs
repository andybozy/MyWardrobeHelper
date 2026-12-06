use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use x509_parser::oid_registry::{OID_EC_P256, OID_KEY_TYPE_EC_PUBLIC_KEY};

use super::{WardrobeService, audit, normalize_optional, require_identifier, require_name};
use crate::domain::{
    DeviceSession, DeviceSessionLease, OpenDeviceSessionRequest, SessionChallengeResponse,
    TrustedDevice,
};
use crate::error::{AppError, AppResult, SecurityError};

const CHALLENGE_TTL_SECONDS: u32 = 60;
const PROOF_PREFIX: &str = "MyWardrobeHelper/v1/session";
const SECRET_HEX_LENGTH: usize = 64;
const LEGACY_BEARER_LENGTH: usize = 48;

impl WardrobeService {
    pub async fn issue_session_challenge(
        &self,
        device_id: &str,
    ) -> AppResult<SessionChallengeResponse> {
        let device_id = device_id_for_proof(device_id)?;
        let challenge = random_hex::<32>()?;
        let saved = self
            .repository
            .save_device_challenge(device_id, &secret_digest(&challenge), CHALLENGE_TTL_SECONDS)
            .await?;
        if !saved {
            self.active_device_for_proof(device_id).await?;
            return Err(SecurityError::SessionProofInvalid.into());
        }
        Ok(SessionChallengeResponse {
            challenge,
            expires_in_seconds: CHALLENGE_TTL_SECONDS,
        })
    }

    pub async fn open_device_session(
        &self,
        input: OpenDeviceSessionRequest,
    ) -> AppResult<DeviceSessionLease> {
        let device_id = device_id_for_proof(&input.device_id)?;
        let device = self.active_device_for_proof(device_id).await?;
        if !valid_challenge(&input.challenge) || !verify_proof(&device.certificate_pem, &input) {
            return Err(SecurityError::SessionProofInvalid.into());
        }

        let transport_kind =
            require_name("transport_kind", "transport kind", input.transport_kind)?;
        let transport_address = normalize_optional(input.transport_address);
        let token = random_hex::<32>()?;
        let session_id = format!("session-{}", random_hex::<16>()?);
        let session = self
            .repository
            .open_proven_session(
                device_id,
                &secret_digest(&input.challenge),
                &session_id,
                &secret_digest(&token),
                &transport_kind,
                transport_address.as_deref(),
            )
            .await?;
        let Some(session) = session else {
            self.active_device_for_proof(device_id).await?;
            return Err(SecurityError::SessionProofInvalid.into());
        };

        audit(
            "session.open",
            serde_json::json!({
                "session_id": session.id,
                "device_id": session.device_id,
                "expires_at": session.expires_at,
            }),
        );
        Ok(DeviceSessionLease {
            session,
            session_token: token,
        })
    }

    pub async fn authorize_device_session(&self, bearer: &str) -> AppResult<DeviceSession> {
        let current_format = bearer.len() == SECRET_HEX_LENGTH && lower_hex(bearer);
        let legacy_format = bearer.len() == LEGACY_BEARER_LENGTH
            && bearer.bytes().all(|byte| byte.is_ascii_alphanumeric());
        if !current_format && !legacy_format {
            return Err(SecurityError::SessionRequired.into());
        }
        let record = self
            .repository
            .find_session_by_bearer(&secret_digest(bearer))
            .await?
            .ok_or(SecurityError::SessionRequired)?;
        require_active_device(&record.device_status, SecurityError::SessionRequired)?;
        if !current_format {
            return Err(SecurityError::RepairRequired.into());
        }
        match record.session.status.as_str() {
            "active" if record.unexpired => Ok(record.session),
            "active" | "expired" => Err(SecurityError::SessionExpired.into()),
            "closed" => Err(SecurityError::SessionClosed.into()),
            _ => Err(SecurityError::SessionRequired.into()),
        }
    }

    pub async fn heartbeat_device_session(
        &self,
        session_id: &str,
        bearer: &str,
    ) -> AppResult<DeviceSession> {
        self.require_session_owner(session_id, bearer).await?;
        let session = self
            .repository
            .heartbeat_device_session(session_id, &secret_digest(bearer))
            .await?;
        let Some(session) = session else {
            self.require_session_owner(session_id, bearer).await?;
            return Err(SecurityError::SessionRequired.into());
        };
        audit(
            "session.heartbeat",
            serde_json::json!({
                "session_id": session.id,
                "device_id": session.device_id,
                "expires_at": session.expires_at,
            }),
        );
        Ok(session)
    }

    pub async fn close_authorized_device_session(
        &self,
        session_id: &str,
        bearer: &str,
        reason: &str,
    ) -> AppResult<()> {
        self.require_session_owner(session_id, bearer).await?;
        let reason = require_name("reason", "session close reason", reason.to_string())?;
        let closed = self
            .repository
            .close_device_session(session_id, &secret_digest(bearer), &reason)
            .await?;
        if !closed {
            self.require_session_owner(session_id, bearer).await?;
            return Err(SecurityError::SessionRequired.into());
        }
        audit(
            "session.close",
            serde_json::json!({ "session_id": session_id }),
        );
        Ok(())
    }

    pub async fn revoke_trusted_device(&self, device_id: &str) -> AppResult<Option<()>> {
        let device_id = require_identifier("device id", device_id)?;
        if !self.repository.revoke_trusted_device(device_id).await? {
            return Ok(None);
        }
        audit(
            "device.revoke",
            serde_json::json!({ "device_id": device_id }),
        );
        Ok(Some(()))
    }

    async fn require_session_owner(&self, session_id: &str, bearer: &str) -> AppResult<()> {
        let session = self.authorize_device_session(bearer).await?;
        if session.id != session_id {
            return Err(SecurityError::Forbidden.into());
        }
        Ok(())
    }

    async fn active_device_for_proof(&self, device_id: &str) -> AppResult<TrustedDevice> {
        let device = self
            .repository
            .get_trusted_device(device_id)
            .await?
            .ok_or(SecurityError::SessionProofInvalid)?;
        require_active_device(&device.status, SecurityError::SessionProofInvalid)?;
        Ok(device)
    }
}

fn require_active_device(status: &str, unknown: SecurityError) -> AppResult<()> {
    match status {
        "active" => Ok(()),
        "revoked" => Err(SecurityError::DeviceRevoked.into()),
        "repair_required" => Err(SecurityError::RepairRequired.into()),
        _ => Err(unknown.into()),
    }
}

fn device_id_for_proof(device_id: &str) -> AppResult<&str> {
    if device_id.is_empty() || device_id.len() > 128 || device_id.contains(['\n', '\r']) {
        return Err(SecurityError::SessionProofInvalid.into());
    }
    Ok(device_id)
}

fn valid_challenge(challenge: &str) -> bool {
    challenge.len() == SECRET_HEX_LENGTH && lower_hex(challenge)
}

fn lower_hex(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn proof_message(input: &OpenDeviceSessionRequest) -> String {
    format!("{PROOF_PREFIX}\n{}\n{}", input.device_id, input.challenge)
}

fn verify_proof(certificate_pem: &str, input: &OpenDeviceSessionRequest) -> bool {
    let hex = &input.signature_der_hex;
    if !(16..=144).contains(&hex.len()) || !hex.len().is_multiple_of(2) || !lower_hex(hex) {
        return false;
    }
    let signature: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&hex[index..index + 2], 16).expect("validated lowercase hex")
        })
        .collect();
    let Ok((_, pem)) = x509_parser::pem::parse_x509_pem(certificate_pem.as_bytes()) else {
        return false;
    };
    let Ok((_, certificate)) = x509_parser::parse_x509_certificate(&pem.contents) else {
        return false;
    };
    let public_key = certificate.public_key();
    let curve = public_key
        .algorithm
        .parameters
        .as_ref()
        .and_then(|params| params.as_oid().ok());
    if public_key.algorithm.algorithm != OID_KEY_TYPE_EC_PUBLIC_KEY || curve != Some(OID_EC_P256) {
        return false;
    }
    UnparsedPublicKey::new(
        &ECDSA_P256_SHA256_ASN1,
        public_key.subject_public_key.data.as_ref(),
    )
    .verify(proof_message(input).as_bytes(), &signature)
    .is_ok()
}

fn random_hex<const N: usize>() -> AppResult<String> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AppError::config("system randomness unavailable"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn secret_digest(secret: &str) -> String {
    format!("{:x}", Sha256::digest(secret.as_bytes()))
}
