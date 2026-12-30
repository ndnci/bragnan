-- Folders among a person's favorites, as files are (ADR-0276).
CREATE TABLE folder_favorites (
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    folder_id   uuid NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, folder_id)
);
CREATE INDEX folder_favorites_folder_idx ON folder_favorites (folder_id);

ALTER TABLE folder_favorites ENABLE ROW LEVEL SECURITY;
CREATE POLICY folder_favorites_own ON folder_favorites FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM folders d WHERE d.id = folder_id));
GRANT SELECT, INSERT, UPDATE, DELETE ON folder_favorites TO bragnan_app;

-- Files and folders on screen follow what others do with them, and what Bragnan does (ADR-0189).
CREATE FUNCTION tell_space_of_files() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    r record;
BEGIN
    IF TG_OP = 'DELETE' THEN r := OLD; ELSE r := NEW; END IF;
    PERFORM pg_notify('bragnan_changes', 'files:s:' || r.workspace_id);
    RETURN NULL;
END $$;
DO $$
DECLARE
    t record;
BEGIN
    FOR t IN SELECT * FROM (VALUES
        ('files', 'tell_space_of_files()'),
        ('folders', 'tell_space_of_files()'),
        ('file_favorites', 'tell_person_of_change(''files'')'),
        ('folder_favorites', 'tell_person_of_change(''files'')')
    ) v (name, call) LOOP
        EXECUTE format(
            'CREATE TRIGGER %I AFTER INSERT OR UPDATE OR DELETE ON %I FOR EACH ROW
                 WHEN (current_setting(''app.restoring'', true) IS DISTINCT FROM ''on'') EXECUTE FUNCTION %s',
            t.name || '_tell', t.name, t.call);
    END LOOP;
END $$;
