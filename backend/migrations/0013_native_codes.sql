-- One-time codes of the native sign-in (ADR 0012). Only the SHA-256 hash is stored.
CREATE TABLE native_codes (
    code_hash  bytea PRIMARY KEY CHECK (octet_length(code_hash) = 32),
    user_id    bigint NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    challenge  text NOT NULL CHECK (char_length(challenge) = 64),
    expires_at timestamptz NOT NULL
);
