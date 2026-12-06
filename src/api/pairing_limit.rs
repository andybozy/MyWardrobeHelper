use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(600);
const PER_PEER: usize = 5;
const GLOBAL: usize = 30;

#[derive(Clone, Default)]
pub struct PairingRateLimit {
    enrollment: Arc<Mutex<Window>>,
    session_challenges: Arc<Mutex<Window>>,
    proof_failures: Arc<Mutex<Window>>,
}

#[derive(Default)]
struct Window {
    next_id: u64,
    attempts: VecDeque<Entry>,
}

struct Entry {
    id: u64,
    peer: IpAddr,
    started_at: Instant,
}

pub(super) struct Attempt {
    window: Arc<Mutex<Window>>,
    id: u64,
    retained: bool,
}

impl PairingRateLimit {
    pub(super) fn reserve(&self, peer: IpAddr) -> Result<Attempt, Duration> {
        Self::reserve_at(&self.enrollment, peer.to_canonical(), Instant::now())
    }

    pub(super) fn reserve_challenge(&self, peer: IpAddr) -> Result<Attempt, Duration> {
        Self::reserve_at(
            &self.session_challenges,
            peer.to_canonical(),
            Instant::now(),
        )
    }

    pub(super) fn reserve_proof(&self, peer: IpAddr) -> Result<Attempt, Duration> {
        Self::reserve_at(&self.proof_failures, peer.to_canonical(), Instant::now())
    }

    fn reserve_at(
        window: &Arc<Mutex<Window>>,
        peer: IpAddr,
        now: Instant,
    ) -> Result<Attempt, Duration> {
        let mut state = window.lock().expect("pairing rate limit");
        state
            .attempts
            .retain(|entry| now.saturating_duration_since(entry.started_at) < WINDOW);
        let global_wait = if state.attempts.len() >= GLOBAL {
            state.attempts.iter().map(|entry| entry.started_at).min()
        } else {
            None
        };
        let matching = state.attempts.iter().filter(|entry| entry.peer == peer);
        let peer_wait = if matching.clone().count() >= PER_PEER {
            matching.map(|entry| entry.started_at).min()
        } else {
            None
        };
        if let Some(threshold) = global_wait.into_iter().chain(peer_wait).max() {
            return Err(WINDOW.saturating_sub(now.saturating_duration_since(threshold)));
        }
        let id = state.next_id;
        state.next_id = id.wrapping_add(1);
        state.attempts.push_back(Entry {
            id,
            peer,
            started_at: now,
        });
        Ok(Attempt {
            window: window.clone(),
            id,
            retained: false,
        })
    }
}

impl Attempt {
    pub(super) fn retain(mut self) {
        self.retained = true;
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if !self.retained {
            self.window
                .lock()
                .expect("pairing rate limit")
                .attempts
                .retain(|entry| entry.id != self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    #[test]
    fn pairing_limits_are_shared_and_reclaim_expired_reservations() {
        let limiter = PairingRateLimit::default();
        let start = Instant::now();
        for host in 1..=6 {
            for _ in 0..PER_PEER {
                let peer = Ipv4Addr::new(192, 0, 2, host).into();
                PairingRateLimit::reserve_at(&limiter.enrollment, peer, start)
                    .unwrap()
                    .retain();
            }
        }
        let seventh_peer = Ipv4Addr::new(192, 0, 2, 7).into();
        let one_minute_later = start + Duration::from_secs(60);
        let shared = limiter.clone();
        let wait =
            PairingRateLimit::reserve_at(&shared.enrollment, seventh_peer, one_minute_later).err();
        assert_eq!(wait, Some(Duration::from_secs(540)));
        assert!(
            PairingRateLimit::reserve_at(&limiter.enrollment, seventh_peer, start + WINDOW).is_ok()
        );
    }

    #[test]
    fn pairing_limits_reserve_in_flight_capacity_and_refund_success() {
        let limiter = PairingRateLimit::default();
        let peer: IpAddr = Ipv4Addr::LOCALHOST.into();
        let mut reservations: Vec<_> = (0..PER_PEER)
            .map(|_| limiter.reserve(peer).unwrap())
            .collect();
        let mapped = Ipv4Addr::LOCALHOST.to_ipv6_mapped().into();
        assert!(limiter.reserve(mapped).is_err());
        assert!(limiter.reserve_proof(peer).is_ok());
        reservations.pop();
        assert!(limiter.reserve(peer).is_ok());
    }
}
