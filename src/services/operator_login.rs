use std::fmt::Write as _;
use std::path::Path;

use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};

use crate::db;
use crate::error::{AppError, AppResult};

/// Issue one local bootstrap credential. Issuing another immediately replaces it.
pub async fn issue(database: &Path) -> AppResult<String> {
    let mut random = [0u8; 32];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
    let mut credential = String::with_capacity(random.len() * 2);
    for byte in random {
        write!(credential, "{byte:02x}").expect("writing to a String is infallible");
    }
    let digest = Sha256::digest(credential.as_bytes());
    let mut connection = db::open_connection(database).await?;
    sqlx::query(
        "INSERT INTO operator_login (slot, credential_digest, expires_at)
         VALUES (1, ?, unixepoch() + 600)
         ON CONFLICT(slot) DO UPDATE SET credential_digest = excluded.credential_digest,
                                         expires_at = excluded.expires_at",
    )
    .bind(digest.as_slice())
    .execute(&mut connection)
    .await
    .map_err(|error| AppError::database("issue one-time operator login", error))?;
    Ok(credential)
}

/// Consume a matching, unexpired credential exactly once, across server processes.
pub async fn consume(database: &Path, credential: &str) -> AppResult<bool> {
    if credential.len() != 64 || !credential.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(false);
    }
    let mut connection = db::open_connection(database).await?;
    let result = sqlx::query(
        "DELETE FROM operator_login
         WHERE slot = 1 AND credential_digest = ? AND expires_at > unixepoch()",
    )
    .bind(Sha256::digest(credential.as_bytes()).as_slice())
    .execute(&mut connection)
    .await
    .map_err(|error| AppError::database("consume one-time operator login", error))?;
    Ok(result.rows_affected() == 1)
}
