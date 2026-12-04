-- Configured model providers (BYOK). Keys are envelope-encrypted (ADR-0006, purpose "provider.key").
-- owner_user_id NULL = shared with every user of the tenant, managed by instance administrators.

CREATE FUNCTION app_is_instance_admin() RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT coalesce((SELECT is_instance_admin FROM users WHERE id = app_user() AND tenant_id = app_tenant()), false)
$$;
REVOKE ALL ON FUNCTION app_is_instance_admin() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_is_instance_admin() TO bragnan_app;

CREATE TABLE model_providers (
    id                 uuid PRIMARY KEY,
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    owner_user_id      uuid REFERENCES users(id) ON DELETE CASCADE,
    kind               text NOT NULL,
    label              text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    base_url           text CHECK (base_url IS NULL OR char_length(base_url) <= 500),
    -- Private/loopback destinations (e.g. a local Ollama): administrators only (SSRF).
    allow_private      boolean NOT NULL DEFAULT false,
    key_version        integer,
    wrapped_dek        bytea,
    ciphertext         bytea,
    key_hint           text CHECK (key_hint IS NULL OR char_length(key_hint) <= 8),
    default_model      text CHECK (default_model IS NULL OR char_length(default_model) <= 200),
    enabled            boolean NOT NULL DEFAULT true,
    is_default         boolean NOT NULL DEFAULT false,
    models             jsonb,
    models_fetched_at  timestamptz,
    created_by         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    CHECK ((key_version IS NULL) = (ciphertext IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL))
);
CREATE UNIQUE INDEX model_providers_one_default
    ON model_providers (tenant_id, coalesce(owner_user_id, '00000000-0000-0000-0000-000000000000'::uuid))
    WHERE is_default;

ALTER TABLE model_providers ENABLE ROW LEVEL SECURITY;

CREATE POLICY model_providers_read ON model_providers FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND (owner_user_id IS NULL OR owner_user_id = app_user()));
CREATE POLICY model_providers_own_write ON model_providers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id = app_user() AND NOT allow_private);
CREATE POLICY model_providers_shared_write ON model_providers FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND owner_user_id IS NULL AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND owner_user_id IS NULL AND app_is_instance_admin());

GRANT SELECT, INSERT, UPDATE, DELETE ON model_providers TO bragnan_app;
