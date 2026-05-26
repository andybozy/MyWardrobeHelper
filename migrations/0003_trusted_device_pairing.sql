CREATE TABLE pairing_approvals (
    id TEXT PRIMARY KEY NOT NULL,
    pairing_code TEXT NOT NULL UNIQUE,
    requested_device_name TEXT,
    status TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    consumed_at TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE trusted_devices (
    id TEXT PRIMARY KEY NOT NULL,
    display_name TEXT NOT NULL,
    certificate_pem TEXT NOT NULL,
    certificate_fingerprint_sha256 TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL,
    paired_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at TEXT,
    revoked_at TEXT,
    notes TEXT
);

CREATE TABLE device_sessions (
    id TEXT PRIMARY KEY NOT NULL,
    device_id TEXT NOT NULL REFERENCES trusted_devices(id) ON DELETE CASCADE,
    session_token_sha256 TEXT NOT NULL,
    status TEXT NOT NULL,
    transport_kind TEXT NOT NULL,
    transport_address TEXT,
    started_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_heartbeat_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    expires_at TEXT NOT NULL,
    ended_at TEXT,
    end_reason TEXT
);

CREATE INDEX idx_pairing_approvals_status ON pairing_approvals(status);
CREATE INDEX idx_pairing_approvals_expires_at ON pairing_approvals(expires_at);
CREATE INDEX idx_trusted_devices_status ON trusted_devices(status);
CREATE INDEX idx_device_sessions_device_id ON device_sessions(device_id);
CREATE INDEX idx_device_sessions_status ON device_sessions(status);
CREATE INDEX idx_device_sessions_expires_at ON device_sessions(expires_at);
