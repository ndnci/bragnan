-- API tokens (C-004): personal tokens for scripts and other programs that call the API.
-- Only a hash is stored; the token is shown once. Tokens never carry administrator rights.

CREATE TABLE api_tokens (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    token_hash    bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    -- The first characters after the prefix, to recognise a token in a list.
    hint          text NOT NULL CHECK (length(hint) BETWEEN 4 AND 12),
    access        text NOT NULL CHECK (access IN ('read', 'full')),
    expires_at    timestamptz NOT NULL,
    last_used_at  timestamptz,
    revoked_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CHECK (expires_at > created_at)
);
CREATE INDEX api_tokens_user_idx ON api_tokens (user_id) WHERE revoked_at IS NULL;

ALTER TABLE api_tokens ENABLE ROW LEVEL SECURITY;
CREATE POLICY api_tokens_own ON api_tokens FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
-- No DELETE: revoking keeps the row for the audit trail.
GRANT SELECT, INSERT, UPDATE ON api_tokens TO bragnan_app;
