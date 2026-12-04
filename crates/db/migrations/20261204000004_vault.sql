-- Vault: envelope-encrypted secrets (ADR-0006). Ciphertext only; the master key never enters the database.

CREATE TABLE secrets (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id   uuid NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    owner_user_id  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind           text NOT NULL CHECK (kind IN ('login', 'api_key', 'note', 'totp', 'provider_key', 'connector_token')),
    name           text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 200),
    -- Non-secret descriptors only (e.g. site URL, provider id). Never credentials.
    metadata       jsonb NOT NULL DEFAULT '{}'::jsonb,
    tags           text[] NOT NULL DEFAULT '{}',
    key_version    integer NOT NULL CHECK (key_version > 0),
    wrapped_dek    bytea NOT NULL,
    ciphertext     bytea NOT NULL,
    expires_at     timestamptz,
    rotate_after   timestamptz,
    last_used_at   timestamptz,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX secrets_owner_idx ON secrets (tenant_id, owner_user_id);
CREATE INDEX secrets_key_version_idx ON secrets (key_version);

CREATE TABLE secret_shares (
    secret_id   uuid NOT NULL REFERENCES secrets(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    granted_by  uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (secret_id, user_id)
);

-- SECURITY DEFINER so the secrets policy can consult shares without recursive RLS evaluation.
CREATE FUNCTION app_shared_secrets() RETURNS uuid[]
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce(array_agg(secret_id), '{}') FROM secret_shares
    WHERE tenant_id = app_tenant() AND user_id = app_user()
$$;
REVOKE ALL ON FUNCTION app_shared_secrets() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_shared_secrets() TO bragnan_app;

ALTER TABLE secrets ENABLE ROW LEVEL SECURITY;
ALTER TABLE secret_shares ENABLE ROW LEVEL SECURITY;

-- Owners have full control; users a secret was shared with may read it (never modify or re-share).
CREATE POLICY secrets_owner ON secrets FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id = app_user() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY secrets_shared_read ON secrets FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND id = ANY (app_shared_secrets()));

CREATE POLICY shares_read ON secret_shares FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (user_id = app_user() OR granted_by = app_user()));
CREATE POLICY shares_owner_write ON secret_shares FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND granted_by = app_user()
           AND EXISTS (SELECT 1 FROM secrets s WHERE s.id = secret_id AND s.owner_user_id = app_user()))
    WITH CHECK (tenant_id = app_tenant() AND granted_by = app_user()
           AND EXISTS (SELECT 1 FROM secrets s WHERE s.id = secret_id AND s.owner_user_id = app_user()));

GRANT SELECT, INSERT, UPDATE, DELETE ON secrets, secret_shares TO bragnan_app;
