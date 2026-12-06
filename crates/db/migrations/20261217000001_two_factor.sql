-- Two-step sign-in (B-008): TOTP enrolment, one-time recovery codes and login challenges.

-- The raw columns are replaced by an envelope-encrypted row that key rotation covers; a confirmed
-- row is the single source of truth for "two-step sign-in is on".
ALTER TABLE users DROP COLUMN totp_secret_enc, DROP COLUMN totp_enabled_at;

-- One row per person. `id` is the user id (the envelope's record id). The row exists while
-- enrolment is pending (confirmed_at IS NULL) or once confirmed; disabling deletes it.
CREATE TABLE user_totp (
    id            uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    key_version   integer NOT NULL,
    wrapped_dek   bytea NOT NULL,
    ciphertext    bytea NOT NULL,
    confirmed_at  timestamptz,
    -- Last accepted time step: a code is never accepted twice.
    last_step     bigint NOT NULL DEFAULT 0,
    created_at    timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE user_totp ENABLE ROW LEVEL SECURITY;
CREATE POLICY user_totp_own ON user_totp FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON user_totp TO bragnan_app;

-- Recovery codes: high-entropy, single use, only their SHA-256 is kept.
CREATE TABLE user_recovery_codes (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash   bytea NOT NULL UNIQUE CHECK (length(code_hash) = 32),
    used_at     timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX user_recovery_codes_user_idx ON user_recovery_codes (user_id) WHERE used_at IS NULL;

ALTER TABLE user_recovery_codes ENABLE ROW LEVEL SECURITY;
CREATE POLICY user_recovery_codes_own ON user_recovery_codes FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON user_recovery_codes TO bragnan_app;

-- After a correct password, a short-lived challenge stands in for the session until the second
-- factor is given. Only reachable on the system path (no identity exists yet).
CREATE TABLE login_challenges (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash    bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    session_kind  text NOT NULL CHECK (session_kind IN ('web', 'mobile', 'extension', 'cli')),
    device_name   text,
    attempts      integer NOT NULL DEFAULT 0,
    expires_at    timestamptz NOT NULL,
    consumed_at   timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX login_challenges_expiry_idx ON login_challenges (expires_at);
ALTER TABLE login_challenges ENABLE ROW LEVEL SECURITY;
-- No policy for bragnan_app: the table is invisible to request-scoped connections.
