-- Passkeys (B-010): WebAuthn credentials that sign people in without a password.

CREATE TABLE user_passkeys (
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The authenticator's credential id (unique across the instance).
    credential_id   bytea NOT NULL UNIQUE CHECK (length(credential_id) BETWEEN 16 AND 1023),
    -- COSE public key exactly as the authenticator sent it; only public material is stored.
    public_key      bytea NOT NULL CHECK (length(public_key) BETWEEN 32 AND 2048),
    algorithm       integer NOT NULL CHECK (algorithm IN (-7, -8, -257)),
    sign_count      bigint NOT NULL DEFAULT 0,
    transports      text[] NOT NULL DEFAULT '{}',
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    -- Synced passkeys (backup eligible) live in a password manager or platform account.
    backup_eligible boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_used_at    timestamptz
);
CREATE INDEX user_passkeys_user_idx ON user_passkeys (user_id);

ALTER TABLE user_passkeys ENABLE ROW LEVEL SECURITY;
CREATE POLICY user_passkeys_own ON user_passkeys FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON user_passkeys TO bragnan_app;

-- A registration or sign-in ceremony: the challenge is single use and lives 5 minutes. Sign-in
-- ceremonies have no user yet. Only reachable on the system path.
CREATE TABLE webauthn_challenges (
    id              uuid PRIMARY KEY,
    challenge_hash  bytea NOT NULL UNIQUE CHECK (length(challenge_hash) = 32),
    purpose         text NOT NULL CHECK (purpose IN ('register', 'login')),
    tenant_id       uuid REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid REFERENCES users(id) ON DELETE CASCADE,
    session_kind    text NOT NULL DEFAULT 'web' CHECK (session_kind IN ('web', 'mobile', 'extension', 'cli')),
    expires_at      timestamptz NOT NULL,
    consumed_at     timestamptz,
    created_at      timestamptz NOT NULL DEFAULT now(),
    CHECK ((purpose = 'register') = (user_id IS NOT NULL))
);
CREATE INDEX webauthn_challenges_expiry_idx ON webauthn_challenges (expires_at);
ALTER TABLE webauthn_challenges ENABLE ROW LEVEL SECURITY;
-- No policy for bragnan_app.
