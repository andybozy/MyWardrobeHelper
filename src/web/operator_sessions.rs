use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};

const SESSION_LIMIT: usize = 256;
const LOGIN_LIMIT: usize = 256;
const SESSION_IDLE: Duration = Duration::from_secs(30 * 60);
const SESSION_LIFETIME: Duration = Duration::from_secs(8 * 60 * 60);
const LOGIN_LIFETIME: Duration = Duration::from_secs(10 * 60);
const TOKEN_BYTES: usize = 32;
const CSRF_CONTEXT: &[u8] = b"MyWardrobeHelper/v1/operator-csrf";

type TokenDigest = [u8; TOKEN_BYTES];

#[derive(Clone, Default)]
pub(super) struct OperatorSessions {
    state: Arc<Mutex<SessionState>>,
}

#[derive(Default)]
struct SessionState {
    operators: HashMap<TokenDigest, OperatorSession>,
    logins: HashMap<TokenDigest, LoginSession>,
}

struct OperatorSession {
    created_at: Instant,
    last_seen_at: Instant,
    csrf: CsrfToken,
}

struct LoginSession {
    expires_at: Instant,
    csrf: CsrfToken,
}

#[derive(Clone)]
pub(super) struct CsrfToken {
    encoded: Arc<str>,
    key: hmac::Key,
}

impl CsrfToken {
    fn new() -> AppResult<Self> {
        let key = hmac::Key::new(hmac::HMAC_SHA256, &random_bytes()?);
        let encoded = encode_hex(hmac::sign(&key, CSRF_CONTEXT).as_ref()).into();
        Ok(Self { encoded, key })
    }

    pub(super) fn as_str(&self) -> &str {
        &self.encoded
    }

    pub(super) fn matches(&self, supplied: &str) -> bool {
        let Some(tag) = decode_hex(supplied) else {
            return false;
        };
        hmac::verify(&self.key, CSRF_CONTEXT, &tag).is_ok()
    }
}

impl OperatorSessions {
    pub(super) fn create(&self, replace: Option<&str>) -> AppResult<String> {
        let cookie = encode_hex(&random_bytes()?);
        let csrf = CsrfToken::new()?;
        let mut state = self.state.lock().expect("operator session lock");
        let now = Instant::now();
        state.operators.retain(|_, session| session.is_live(now));
        if let Some(old_digest) = replace.and_then(cookie_digest) {
            state.operators.remove(&old_digest);
        }
        if state.operators.len() >= SESSION_LIMIT {
            return Err(AppError::config("too many active local operator sessions"));
        }
        state.operators.insert(
            Sha256::digest(cookie.as_bytes()).into(),
            OperatorSession {
                created_at: now,
                last_seen_at: now,
                csrf,
            },
        );
        Ok(cookie)
    }

    pub(super) fn revoke(&self, token: &str) {
        if let Some(digest) = cookie_digest(token) {
            self.state
                .lock()
                .expect("operator session lock")
                .operators
                .remove(&digest);
        }
    }

    pub(super) fn authorize(&self, token: &str) -> Option<CsrfToken> {
        let digest = cookie_digest(token)?;
        let mut state = self.state.lock().expect("operator session lock");
        let now = Instant::now();
        state.operators.retain(|_, session| session.is_live(now));
        let session = state.operators.get_mut(&digest)?;
        session.last_seen_at = now;
        Some(session.csrf.clone())
    }

    pub(super) fn create_login(&self, replace: Option<&str>) -> AppResult<(String, CsrfToken)> {
        let cookie = encode_hex(&random_bytes()?);
        let csrf = CsrfToken::new()?;
        let mut state = self.state.lock().expect("operator session lock");
        let now = Instant::now();
        state.logins.retain(|_, session| session.expires_at > now);
        if let Some(old_digest) = replace.and_then(cookie_digest) {
            state.logins.remove(&old_digest);
        }
        if state.logins.len() >= LOGIN_LIMIT {
            return Err(AppError::config("too many pending local operator logins"));
        }
        state.logins.insert(
            Sha256::digest(cookie.as_bytes()).into(),
            LoginSession {
                expires_at: now + LOGIN_LIFETIME,
                csrf: csrf.clone(),
            },
        );
        Ok((cookie, csrf))
    }

    pub(super) fn consume_login(&self, id: &str, proof: &str) -> bool {
        let Some(digest) = cookie_digest(id) else {
            return false;
        };
        let mut state = self.state.lock().expect("operator session lock");
        let now = Instant::now();
        state.logins.retain(|_, session| session.expires_at > now);
        if state
            .logins
            .get(&digest)
            .is_some_and(|session| session.csrf.matches(proof))
        {
            state.logins.remove(&digest);
            true
        } else {
            false
        }
    }
}

impl OperatorSession {
    fn is_live(&self, now: Instant) -> bool {
        now.duration_since(self.last_seen_at) < SESSION_IDLE
            && now.duration_since(self.created_at) < SESSION_LIFETIME
    }
}

fn random_bytes() -> AppResult<[u8; TOKEN_BYTES]> {
    let mut bytes = [0; TOKEN_BYTES];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| AppError::config("operating system randomness is unavailable"))?;
    Ok(bytes)
}

fn cookie_digest(token: &str) -> Option<TokenDigest> {
    decode_hex(token)?;
    Some(Sha256::digest(token.as_bytes()).into())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(encoded, "{byte:02x}").expect("writing to a String is infallible");
    }
    encoded
}

fn decode_hex(token: &str) -> Option<[u8; TOKEN_BYTES]> {
    if token.len() != TOKEN_BYTES * 2 {
        return None;
    }
    let mut decoded = [0; TOKEN_BYTES];
    for (decoded, pair) in decoded.iter_mut().zip(token.as_bytes().chunks_exact(2)) {
        *decoded = (hex_digit(pair[0])? << 4) | hex_digit(pair[1])?;
    }
    Some(decoded)
}

fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    #[test]
    fn operator_csrf_tokens_are_independent_and_rotate_with_the_session() {
        let sessions = OperatorSessions::default();
        let first = sessions.create(None).unwrap();
        let second = sessions.create(None).unwrap();
        let first_csrf = sessions.authorize(&first).unwrap();
        let second_csrf = sessions.authorize(&second).unwrap();
        assert!(first_csrf.matches(first_csrf.as_str()));
        assert!(!first_csrf.matches(&first));
        assert!(!first_csrf.matches(second_csrf.as_str()));
        assert!(!first_csrf.matches("invalid"));

        let replacement = sessions.create(Some(&first)).unwrap();
        let new_csrf = sessions.authorize(&replacement).unwrap();
        assert!(sessions.authorize(&first).is_none());
        assert!(!new_csrf.matches(first_csrf.as_str()));
        assert!(sessions.authorize(&second).is_some());
        sessions.revoke(&replacement);
        assert!(sessions.authorize(&replacement).is_none());
    }

    #[test]
    fn operator_and_prelogin_sessions_expire_in_their_respective_windows() {
        let sessions = OperatorSessions::default();
        let idle = sessions.create(None).unwrap();
        let old = sessions.create(None).unwrap();
        let (login, proof) = sessions.create_login(None).unwrap();
        let now = Instant::now();
        {
            let mut state = sessions.state.lock().unwrap();
            state
                .operators
                .get_mut(&cookie_digest(&idle).unwrap())
                .unwrap()
                .last_seen_at = now - SESSION_IDLE;
            state
                .operators
                .get_mut(&cookie_digest(&old).unwrap())
                .unwrap()
                .created_at = now - SESSION_LIFETIME;
            state
                .logins
                .get_mut(&cookie_digest(&login).unwrap())
                .unwrap()
                .expires_at = now;
        }
        assert!(sessions.authorize(&idle).is_none());
        assert!(sessions.authorize(&old).is_none());
        assert!(!sessions.consume_login(&login, proof.as_str()));
    }

    #[test]
    fn prelogin_proof_is_bound_to_the_cookie_and_consumed_once() {
        let sessions = OperatorSessions::default();
        let (login, proof) = sessions.create_login(None).unwrap();
        let (other, other_proof) = sessions.create_login(None).unwrap();
        assert!(!sessions.consume_login(&login, other_proof.as_str()));
        let barrier = Barrier::new(8);
        let consumed = std::thread::scope(|scope| {
            let callers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        sessions.consume_login(&login, proof.as_str())
                    })
                })
                .collect();
            callers
                .into_iter()
                .map(|caller| caller.join().unwrap())
                .filter(|success| *success)
                .count()
        });
        assert_eq!(consumed, 1);
        assert!(sessions.consume_login(&other, other_proof.as_str()));
    }

    #[test]
    fn prelogin_replaces_a_browser_slot_and_enforces_capacity() {
        let sessions = OperatorSessions::default();
        let (old, old_proof) = sessions.create_login(None).unwrap();
        for _ in 1..LOGIN_LIMIT {
            assert!(sessions.create_login(None).is_ok());
        }
        assert!(sessions.create_login(None).is_err());
        let (replacement, proof) = sessions.create_login(Some(&old)).unwrap();
        assert!(!sessions.consume_login(&old, old_proof.as_str()));
        assert!(sessions.consume_login(&replacement, proof.as_str()));
        assert!(sessions.create_login(None).is_ok());
    }
}
