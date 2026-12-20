-- The workshop (ADR-0090): software a person's assistant installs and keeps, in a home directory the
-- sandbox's controller holds. Bragnan keeps what was installed, never the home itself.

CREATE TABLE workshops (
    -- Names the home at the controller. A new one after starting over.
    id              uuid PRIMARY KEY,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL UNIQUE REFERENCES users(id) ON DELETE CASCADE,
    -- What the person asked from the screen and is not finished, since when, and why the last one
    -- failed.
    work            text CHECK (work IN ('uninstall', 'snapshot', 'restore', 'reinstall', 'reset')),
    work_since      timestamptz,
    work_error      text CHECK (length(work_error) <= 2000),
    created_at      timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE workshops ENABLE ROW LEVEL SECURITY;
CREATE POLICY workshops_own ON workshops FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON workshops TO bragnan_app;

CREATE TABLE workshop_packages (
    workshop_id     uuid NOT NULL REFERENCES workshops(id) ON DELETE CASCADE,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- python (PyPI), node (npm) or system (conda-forge).
    source          text NOT NULL CHECK (source IN ('python', 'node', 'system')),
    name            text NOT NULL CHECK (length(name) BETWEEN 1 AND 200),
    -- As it was asked for, its version included: what installs it again.
    spec            text NOT NULL CHECK (length(spec) BETWEEN 1 AND 200),
    -- The request that installed it; none once that request is deleted.
    run_id          uuid REFERENCES runs(id) ON DELETE SET NULL,
    installed_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workshop_id, source, name)
);
CREATE INDEX workshop_packages_run_idx ON workshop_packages (run_id) WHERE run_id IS NOT NULL;

ALTER TABLE workshop_packages ENABLE ROW LEVEL SECURITY;
CREATE POLICY workshop_packages_own ON workshop_packages FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON workshop_packages TO bragnan_app;

CREATE TABLE workshop_snapshots (
    workshop_id     uuid NOT NULL REFERENCES workshops(id) ON DELETE CASCADE,
    tenant_id       uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id         uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            text NOT NULL CHECK (name ~ '^[0-9]{8}-[0-9]{6}$'),
    -- What was about to be installed; empty when the person asked for the snapshot.
    before          text[] NOT NULL DEFAULT '{}',
    -- What was installed then: [{source, name, spec}].
    packages        jsonb NOT NULL DEFAULT '[]',
    created_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (workshop_id, name)
);

ALTER TABLE workshop_snapshots ENABLE ROW LEVEL SECURITY;
CREATE POLICY workshop_snapshots_own ON workshop_snapshots FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON workshop_snapshots TO bragnan_app;

-- The homes to delete at the controller: those of workshops started over, and of people deleted.
-- For the worker only.
CREATE TABLE workshop_removals (
    workshop_id     uuid PRIMARY KEY,
    created_at      timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE workshop_removals ENABLE ROW LEVEL SECURITY;

CREATE FUNCTION remove_workshop_home() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    INSERT INTO workshop_removals (workshop_id) VALUES (OLD.id) ON CONFLICT DO NOTHING;
    RETURN NULL;
END $$;
REVOKE ALL ON FUNCTION remove_workshop_home() FROM PUBLIC;
CREATE TRIGGER workshops_removed AFTER DELETE ON workshops
    FOR EACH ROW EXECUTE FUNCTION remove_workshop_home();

-- The fourth optional feature of the code sandbox (ADR-0045).
ALTER TABLE instance_settings ADD COLUMN sandbox_workshop boolean;

DROP FUNCTION set_sandbox_features(boolean, boolean, boolean);
CREATE FUNCTION set_sandbox_features(
    p_internet boolean, p_browser boolean, p_app_builds boolean, p_workshop boolean
) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NOT app_is_instance_admin() THEN
        RAISE EXCEPTION 'only instance administrators can change the code sandbox' USING ERRCODE = '42501';
    END IF;
    UPDATE instance_settings
       SET sandbox_internet = p_internet, sandbox_browser = p_browser,
           sandbox_app_builds = p_app_builds, sandbox_workshop = p_workshop, updated_at = now();
END $$;
REVOKE ALL ON FUNCTION set_sandbox_features(boolean, boolean, boolean, boolean) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION set_sandbox_features(boolean, boolean, boolean, boolean) TO bragnan_app;
