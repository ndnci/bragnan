-- Apps (ADR-0018).
--
-- app_packages: the instance catalogue, content-addressed by the checksum of the package index.
-- Administrators add packages (upload or registry); everyone may read the catalogue.
-- app_blocks: the emergency switch. A blocked app id, version (checksum) or publisher key never
-- runs, whatever users installed.
-- app_installs: what each user installed, the exact version (pinned or not), the previous version
-- for rollback, and the permissions the user accepted.
-- app_secrets: values the user gave an app (an API key...), envelope-encrypted ("app.secret").

CREATE TABLE app_packages (
    checksum    text PRIMARY KEY CHECK (checksum ~ '^[0-9a-f]{64}$'),
    app_id      text NOT NULL CHECK (char_length(app_id) BETWEEN 3 AND 100),
    version     text NOT NULL CHECK (char_length(version) BETWEEN 5 AND 64),
    manifest    jsonb NOT NULL,
    -- Publisher key (base64) whose signature verified; NULL for unsigned packages.
    signer      text,
    -- Whether the signer is one of the instance's trusted publisher keys when it was added.
    trusted     boolean NOT NULL DEFAULT false,
    source      text NOT NULL CHECK (source IN ('upload', 'registry')),
    bytes       bytea NOT NULL,
    size        bigint NOT NULL CHECK (size > 0),
    added_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    added_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (app_id, version)
);
CREATE INDEX app_packages_app ON app_packages (app_id, added_at DESC);

ALTER TABLE app_packages ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_packages_read ON app_packages FOR SELECT TO bragnan_app USING (true);
CREATE POLICY app_packages_admin ON app_packages FOR ALL TO bragnan_app
    USING (app_is_instance_admin()) WITH CHECK (app_is_instance_admin());
GRANT SELECT, INSERT, DELETE ON app_packages TO bragnan_app;

CREATE TABLE app_blocks (
    id          uuid PRIMARY KEY,
    app_id      text,
    checksum    text,
    signer      text,
    reason      text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    CHECK (num_nonnulls(app_id, checksum, signer) = 1)
);

ALTER TABLE app_blocks ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_blocks_read ON app_blocks FOR SELECT TO bragnan_app USING (true);
CREATE POLICY app_blocks_admin ON app_blocks FOR ALL TO bragnan_app
    USING (app_is_instance_admin()) WITH CHECK (app_is_instance_admin());
GRANT SELECT, INSERT, DELETE ON app_blocks TO bragnan_app;

-- Why a package may not run, or NULL. Readable by everyone: it only names public catalogue facts.
CREATE FUNCTION app_block_reason(p_checksum text) RETURNS text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT b.reason FROM app_blocks b JOIN app_packages p ON p.checksum = p_checksum
    WHERE b.checksum = p.checksum OR b.app_id = p.app_id OR b.signer = p.signer
    ORDER BY b.created_at DESC LIMIT 1
$$;
REVOKE ALL ON FUNCTION app_block_reason(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_block_reason(text) TO bragnan_app;

CREATE TABLE app_installs (
    tenant_id          uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id            uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    app_id             text NOT NULL,
    checksum           text NOT NULL REFERENCES app_packages(checksum),
    previous_checksum  text REFERENCES app_packages(checksum),
    enabled            boolean NOT NULL DEFAULT true,
    pinned             boolean NOT NULL DEFAULT false,
    -- The permissions the user accepted (the manifest's "permissions" at install or update time).
    granted            jsonb NOT NULL,
    installed_at       timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, user_id, app_id)
);
CREATE INDEX app_installs_checksum ON app_installs (checksum);

ALTER TABLE app_installs ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_installs_own ON app_installs FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_installs TO bragnan_app;

CREATE TABLE app_secrets (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL,
    user_id      uuid NOT NULL,
    app_id       text NOT NULL,
    name         text NOT NULL CHECK (name ~ '^[a-z0-9_]{1,32}$'),
    key_version  integer NOT NULL,
    wrapped_dek  bytea NOT NULL,
    ciphertext   bytea NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id, app_id, name),
    FOREIGN KEY (tenant_id, user_id, app_id) REFERENCES app_installs ON DELETE CASCADE
);

ALTER TABLE app_secrets ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_secrets_own ON app_secrets FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_secrets TO bragnan_app;
