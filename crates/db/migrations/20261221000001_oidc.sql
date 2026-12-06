-- Sign-in with an OpenID Connect provider (B-009).

-- Accounts linked to a provider identity. The (issuer, subject) pair is the provider's stable id
-- for the person; the email is only a label (it can change at the provider).
CREATE TABLE user_identities (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    issuer        text NOT NULL CHECK (length(issuer) BETWEEN 1 AND 500),
    subject       text NOT NULL CHECK (length(subject) BETWEEN 1 AND 255),
    email         citext,
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz,
    UNIQUE (issuer, subject)
);
CREATE INDEX user_identities_user_idx ON user_identities (user_id);

ALTER TABLE user_identities ENABLE ROW LEVEL SECURITY;
-- People see and remove their own links; links are only created on the system path, after the
-- provider proved the identity.
CREATE POLICY user_identities_own ON user_identities FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, DELETE ON user_identities TO bragnan_app;

-- One sign-in or link attempt: single use, 10 minutes, tied to the browser that started it by a
-- cookie whose hash is kept here. Only reachable on the system path.
CREATE TABLE oidc_states (
    id             uuid PRIMARY KEY,
    state_hash     bytea NOT NULL UNIQUE CHECK (length(state_hash) = 32),
    binding_hash   bytea NOT NULL CHECK (length(binding_hash) = 32),
    nonce          text NOT NULL,
    code_verifier  text NOT NULL,
    -- Set when a signed-in person links their account; NULL for a sign-in.
    tenant_id      uuid REFERENCES tenants(id) ON DELETE CASCADE,
    user_id        uuid REFERENCES users(id) ON DELETE CASCADE,
    session_kind   text NOT NULL CHECK (session_kind IN ('web', 'mobile', 'extension', 'cli')),
    expires_at     timestamptz NOT NULL,
    consumed_at    timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CHECK ((tenant_id IS NULL) = (user_id IS NULL))
);
CREATE INDEX oidc_states_expiry_idx ON oidc_states (expires_at);
ALTER TABLE oidc_states ENABLE ROW LEVEL SECURITY;
-- No policy for bragnan_app.
