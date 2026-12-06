CREATE TABLE operator_login (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    credential_digest BLOB NOT NULL CHECK (length(credential_digest) = 32),
    expires_at INTEGER NOT NULL
);

-- Earlier approvals stored the short-lived secret itself. Preserve their audit rows.
UPDATE pairing_approvals
SET pairing_code = 'retired:' || id,
    status = CASE WHEN status = 'pending' THEN 'expired' ELSE status END;

CREATE TABLE authority_anchor (
    slot INTEGER PRIMARY KEY CHECK (slot = 1),
    fingerprint_sha256 BLOB NOT NULL CHECK (length(fingerprint_sha256) = 32)
);
