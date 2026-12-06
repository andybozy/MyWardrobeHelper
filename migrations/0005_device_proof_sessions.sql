-- The previous protocol identified devices using public certificate text.
-- Preserve their records and require a new, locally approved enrollment.
UPDATE trusted_devices SET status = 'repair_required' WHERE status = 'active';
UPDATE device_sessions
SET status = 'closed', ended_at = CURRENT_TIMESTAMP, end_reason = 'security-upgrade'
WHERE status = 'active';

CREATE TABLE device_challenges (
    device_id TEXT PRIMARY KEY NOT NULL REFERENCES trusted_devices(id) ON DELETE CASCADE,
    challenge_sha256 TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX idx_active_session_device ON device_sessions(device_id) WHERE status = 'active';
CREATE UNIQUE INDEX idx_device_session_token_digest ON device_sessions(session_token_sha256);
