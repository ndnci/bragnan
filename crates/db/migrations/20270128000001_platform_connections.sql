-- The self-hosting platform this instance runs on (Coolify, Dokploy, OpenShip; ADR-0064): the
-- address and token an administrator gave, and the last change Bragnan asked for through it.
-- The token is sealed by the vault (purpose "platform.token"). Instance administrators only.
CREATE TABLE platform_connections (
    id                  uuid PRIMARY KEY,
    tenant_id           uuid NOT NULL UNIQUE REFERENCES tenants(id) ON DELETE CASCADE,
    platform            text NOT NULL CHECK (platform IN ('coolify', 'dokploy', 'openship')),
    -- The origin only: scheme, host and port.
    address             text NOT NULL CHECK (char_length(address) BETWEEN 8 AND 300),
    -- This deployment on the platform, and the name it has there.
    resource_id         text NOT NULL CHECK (resource_id ~ '^[A-Za-z0-9_-]{1,128}$'),
    resource_name       text NOT NULL CHECK (char_length(resource_name) BETWEEN 1 AND 200),
    key_version         integer NOT NULL,
    wrapped_dek         bytea NOT NULL,
    ciphertext          bytea NOT NULL,
    -- Last four characters of the token, to recognise it.
    token_hint          text CHECK (token_hint IS NULL OR char_length(token_hint) <= 4),
    last_test_at        timestamptz,
    -- A stable code (unauthorized, forbidden, unreachable…); NULL when the last test went well.
    last_test_error     text CHECK (last_test_error IS NULL OR char_length(last_test_error) <= 40),
    -- The last change asked for: a version, or the optional services that run.
    change_kind         text CHECK (change_kind IN ('update', 'services')),
    change_target       text CHECK (char_length(change_target) <= 64),
    change_state        text CHECK (change_state IN ('running', 'succeeded', 'failed')),
    change_error        text CHECK (char_length(change_error) <= 40),
    change_deployment   text CHECK (change_deployment ~ '^[A-Za-z0-9_-]{1,128}$'),
    change_requested_at timestamptz,
    change_finished_at  timestamptz,
    created_by          uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CHECK ((change_kind IS NULL) = (change_state IS NULL)
           AND (change_kind IS NULL) = (change_target IS NULL)
           AND (change_kind IS NULL) = (change_requested_at IS NULL))
);

ALTER TABLE platform_connections ENABLE ROW LEVEL SECURITY;
CREATE POLICY platform_connections_admin ON platform_connections FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE, DELETE ON platform_connections TO bragnan_app;
