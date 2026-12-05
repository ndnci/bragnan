-- Secret broker (V-003): short-lived handles that let one tool of one run use one vault item
-- toward one site, without the secret reaching the model. Only a SHA-256 of the handle is kept.

CREATE TABLE secret_grants (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    secret_id    uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    run_id       uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    tool         text NOT NULL CHECK (char_length(tool) BETWEEN 1 AND 64),
    site         text NOT NULL CHECK (char_length(site) BETWEEN 1 AND 253),
    handle_hash  bytea NOT NULL UNIQUE CHECK (length(handle_hash) = 32),
    expires_at   timestamptz NOT NULL,
    revoked_at   timestamptz,
    used_at      timestamptz,
    uses         integer NOT NULL DEFAULT 0,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX secret_grants_run_idx ON secret_grants (run_id) WHERE revoked_at IS NULL;

ALTER TABLE secret_grants ENABLE ROW LEVEL SECURITY;
CREATE POLICY secret_grants_own ON secret_grants FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());

GRANT SELECT, INSERT, UPDATE ON secret_grants TO bragnan_app;
