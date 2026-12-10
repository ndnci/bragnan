-- Apps written by the assistant (ADR-0032).
--
-- app_drafts: an app in the making, owned by the person who asked for it. Its sources are text
-- (path -> content); each change bumps the revision. The last build (tests, checks, screenshots)
-- is kept with the package it produced, for that revision only.
-- app_publisher_keys: the key that signs what a person submits to a registry, envelope-encrypted
-- ("app.publisher_key"), made on their first submission.
-- app_packages gains private packages: a draft its author installed for themselves (source
-- 'draft', owner set). Nobody else sees them, administrators included: they manage the shared
-- catalogue, and can still block an app id without reading anyone's draft.

CREATE TABLE app_drafts (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- The manifest's id and version, once it has a valid manifest.
    app_id      text,
    version     text,
    files       jsonb NOT NULL DEFAULT '{}'::jsonb,
    revision    integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    -- The last build: {revision, status, stage, tests, log, checks, screenshots, at}.
    build       jsonb,
    -- The unsigned package of the last successful build, and its checksum.
    package     bytea,
    checksum    text,
    -- The last submission made from this draft.
    submission_id uuid,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX app_drafts_owner ON app_drafts (tenant_id, user_id, updated_at DESC);

ALTER TABLE app_drafts ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_drafts_own ON app_drafts FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_drafts TO bragnan_app;

CREATE TABLE app_publisher_keys (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id      uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Ed25519 public key, base64: what registries and instances see.
    public_key   text NOT NULL,
    key_version  integer NOT NULL,
    wrapped_dek  bytea NOT NULL,
    ciphertext   bytea NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (tenant_id, user_id)
);

ALTER TABLE app_publisher_keys ENABLE ROW LEVEL SECURITY;
CREATE POLICY app_publisher_keys_own ON app_publisher_keys FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON app_publisher_keys TO bragnan_app;

ALTER TABLE app_packages ADD COLUMN owner uuid REFERENCES users(id) ON DELETE CASCADE;
ALTER TABLE app_packages DROP CONSTRAINT app_packages_source_check;
ALTER TABLE app_packages ADD CONSTRAINT app_packages_source_check
    CHECK (source IN ('upload', 'registry', 'draft'));
ALTER TABLE app_packages ADD CONSTRAINT app_packages_draft_owner
    CHECK ((source = 'draft') = (owner IS NOT NULL));
-- The same app id and version may be a draft of several people, and a catalogue package.
ALTER TABLE app_packages DROP CONSTRAINT app_packages_app_id_version_key;
CREATE UNIQUE INDEX app_packages_app_version ON app_packages (app_id, version) WHERE owner IS NULL;
CREATE UNIQUE INDEX app_packages_draft_version ON app_packages (owner, app_id, version) WHERE owner IS NOT NULL;

DROP POLICY app_packages_read ON app_packages;
CREATE POLICY app_packages_read ON app_packages FOR SELECT TO bragnan_app
    USING (owner IS NULL OR owner = app_user());
DROP POLICY app_packages_admin ON app_packages;
CREATE POLICY app_packages_admin ON app_packages FOR ALL TO bragnan_app
    USING (app_is_instance_admin() AND owner IS NULL)
    WITH CHECK (app_is_instance_admin() AND owner IS NULL);
CREATE POLICY app_packages_own_draft ON app_packages FOR ALL TO bragnan_app
    USING (source = 'draft' AND owner = app_user())
    WITH CHECK (source = 'draft' AND owner = app_user());
