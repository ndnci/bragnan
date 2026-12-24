-- A member's own backups (ADR-0136): everything they have in Bragnan at one moment, encrypted, to go back to
-- it. What they hold is a file of kept_files with the same id.
CREATE TABLE member_backups (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    -- Why it was made: asked for, or by itself just before something that changes a lot.
    reason      text NOT NULL CHECK (reason IN ('asked', 'before_import', 'before_undo', 'before_restore')),
    status      text NOT NULL DEFAULT 'waiting' CHECK (status IN ('waiting', 'running', 'ready', 'failed')),
    -- How many of each thing it holds, for its card.
    counts      jsonb NOT NULL DEFAULT '{}',
    error       text CHECK (char_length(error) <= 300),
    created_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);
CREATE INDEX member_backups_user ON member_backups (user_id, created_at DESC);
ALTER TABLE member_backups ENABLE ROW LEVEL SECURITY;
CREATE POLICY member_backups_own ON member_backups FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE, DELETE ON member_backups TO bragnan_app;

-- The files a backup needs are not copied: their objects stay in the storage as long as it is there, even
-- once the files are deleted for good.
CREATE TABLE member_backup_objects (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    backup_id   uuid NOT NULL REFERENCES member_backups(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    backend_id  uuid NOT NULL REFERENCES storage_backends(id),
    object_key  text NOT NULL CHECK (char_length(object_key) <= 512),
    size        bigint NOT NULL CHECK (size >= 0),
    sha256      text NOT NULL CHECK (char_length(sha256) = 64),
    UNIQUE (backup_id, object_key)
);
CREATE INDEX member_backup_objects_at ON member_backup_objects (backend_id, object_key);
ALTER TABLE member_backup_objects ENABLE ROW LEVEL SECURITY;
CREATE POLICY member_backup_objects_own ON member_backup_objects FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM member_backups b WHERE b.id = backup_id));
GRANT SELECT ON member_backup_objects TO bragnan_app;
CREATE TRIGGER member_backup_objects_orphan AFTER DELETE ON member_backup_objects
    FOR EACH ROW EXECUTE FUNCTION file_versions_orphan();

-- Going back to a backup: which one, the one made of the present just before, and how it went.
CREATE TABLE member_restores (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    backup_id   uuid REFERENCES member_backups(id) ON DELETE SET NULL,
    -- When the backup it went back to was made, which stays known once that one is deleted.
    backup_at   timestamptz NOT NULL,
    before_id   uuid REFERENCES member_backups(id) ON DELETE SET NULL,
    status      text NOT NULL DEFAULT 'waiting' CHECK (status IN ('waiting', 'saving', 'running', 'done', 'failed')),
    report      jsonb NOT NULL DEFAULT '{}',
    error       text CHECK (char_length(error) <= 300),
    created_at  timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);
CREATE INDEX member_restores_user ON member_restores (user_id, created_at DESC);
-- One at a time.
CREATE UNIQUE INDEX member_restores_one ON member_restores (user_id) WHERE status IN ('waiting', 'saving', 'running');
ALTER TABLE member_restores ENABLE ROW LEVEL SECURITY;
CREATE POLICY member_restores_own ON member_restores FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, UPDATE ON member_restores TO bragnan_app;

ALTER TABLE kept_files DROP CONSTRAINT kept_files_kind_check;
ALTER TABLE kept_files ADD CONSTRAINT kept_files_kind_check CHECK (kind IN ('import_archive', 'member_backup'));

-- What a backup needs is in the storage too. An object still used by a file is there once.
CREATE OR REPLACE VIEW stored_objects AS
    SELECT id, tenant_id, backend_id, object_key, size, sha256 FROM file_versions
    UNION ALL
    SELECT id, tenant_id, backend_id, object_key, size, sha256 FROM kept_files
    UNION ALL
    SELECT * FROM (
        SELECT DISTINCT ON (o.backend_id, o.object_key) o.id, o.tenant_id, o.backend_id, o.object_key, o.size, o.sha256
        FROM member_backup_objects o
        WHERE NOT EXISTS (SELECT 1 FROM file_versions v
                          WHERE v.backend_id = o.backend_id AND v.object_key = o.object_key)
        ORDER BY o.backend_id, o.object_key, o.id
    ) held;

-- A change of storage takes what backups need along, whether a file still uses it or not: everything was
-- copied when it switches, and nothing was deleted yet when it goes back.
CREATE FUNCTION member_backup_objects_follow() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    IF NEW.status = 'switched' THEN
        UPDATE member_backup_objects SET backend_id = NEW.target_id
         WHERE tenant_id = NEW.tenant_id AND backend_id = NEW.source_id;
    ELSE
        UPDATE member_backup_objects o SET backend_id = NEW.source_id
          FROM storage_migration_items i
         WHERE i.migration_id = NEW.id AND i.status = 'verified' AND o.object_key = i.object_key
           AND o.tenant_id = NEW.tenant_id AND o.backend_id = NEW.target_id;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER member_backup_objects_follow AFTER UPDATE OF status ON storage_migrations FOR EACH ROW
    WHEN (OLD.status IS DISTINCT FROM NEW.status AND NEW.status IN ('switched', 'rolled_back'))
    EXECUTE FUNCTION member_backup_objects_follow();

-- Going back to a backup is not something that happens: no automation starts, no window is told, and no
-- version is added to a skill. `app.restoring` is set by that transaction alone.
DROP TRIGGER run_events_notify ON run_events;
CREATE TRIGGER run_events_notify AFTER INSERT ON run_events FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION notify_run_event();
DROP TRIGGER task_events_app_events ON task_events;
CREATE TRIGGER task_events_app_events AFTER INSERT ON task_events FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION task_events_to_app_events();
DROP TRIGGER skills_keep_version ON skills;
CREATE TRIGGER skills_keep_version BEFORE UPDATE ON skills FOR EACH ROW
    WHEN ((OLD.description, OLD.instructions, OLD.tools)
          IS DISTINCT FROM (NEW.description, NEW.instructions, NEW.tools)
          AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION skills_keep_version();

-- An import whose content is being taken away, then was: its archive stays, to import it once more.
ALTER TABLE agent_imports DROP CONSTRAINT agent_imports_status_check;
ALTER TABLE agent_imports ADD CONSTRAINT agent_imports_status_check
    CHECK (status IN ('previewed', 'running', 'done', 'failed', 'cancelled', 'undoing', 'undone'));
ALTER TABLE agent_imports
    -- The backups made by themselves just before it, and just before it was undone.
    ADD COLUMN backup_id      uuid REFERENCES member_backups(id) ON DELETE SET NULL,
    ADD COLUMN undo_backup_id uuid REFERENCES member_backups(id) ON DELETE SET NULL,
    ADD COLUMN undone_at      timestamptz,
    -- Why it could not be undone: nothing was taken away then.
    ADD COLUMN undo_error     text CHECK (char_length(undo_error) <= 300);
