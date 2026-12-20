-- Skills that come with Bragnan and skills of the catalog (ADR-0088).

-- `bragnan`: shipped with this version; `catalog`: installed from the public catalog.
ALTER TABLE skills DROP CONSTRAINT skills_source_check;
ALTER TABLE skills ADD CONSTRAINT skills_source_check
    CHECK (source IN ('user', 'agent', 'import', 'bragnan', 'catalog'));

-- What each person received of the shipped skills. A row without a skill is one they deleted (or
-- whose name was already theirs): it is never put back by itself.
CREATE TABLE skill_shipped (
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name       text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    skill_id   uuid REFERENCES skills(id) ON DELETE SET NULL,
    -- The content they received, and whether they changed it since.
    checksum   text NOT NULL CHECK (checksum ~ '^[0-9a-f]{64}$'),
    edited     boolean NOT NULL DEFAULT false,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, user_id, name)
);
CREATE INDEX skill_shipped_skill ON skill_shipped (skill_id);

ALTER TABLE skill_shipped ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_shipped_own ON skill_shipped FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON skill_shipped TO bragnan_app;

-- The set of shipped skills each person is up to date with (a digest): nothing to do while it is
-- the one of the running version.
CREATE TABLE skill_sync (
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id    uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    bundle     text NOT NULL,
    synced_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, user_id)
);

ALTER TABLE skill_sync ENABLE ROW LEVEL SECURITY;
CREATE POLICY skill_sync_own ON skill_sync FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON skill_sync TO bragnan_app;

-- A skill is published like an app, within the same limits (ADR-0077).
ALTER TABLE app_publications
    ADD COLUMN kind text NOT NULL DEFAULT 'app' CHECK (kind IN ('app', 'skill')),
    ADD COLUMN skill_id uuid REFERENCES skills(id) ON DELETE SET NULL;
