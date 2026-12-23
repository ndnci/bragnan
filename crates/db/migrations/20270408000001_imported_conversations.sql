-- Imported conversations keep all that was in them (ADR-0135): what the other agent did on its way to
-- an answer goes with that answer, and a conversation says what it was there.

-- The model, the reasoning, the tools used and the files shown (`ImportedExtra`). Null for what is
-- said here.
ALTER TABLE messages ADD COLUMN imported jsonb;

ALTER TABLE conversations
    -- `chat`: a person took part; `branch`: went another way from its parent; `helper`: work the
    -- other agent gave to one of its own; `automation`: run by itself.
    ADD COLUMN import_kind text CHECK (import_kind IN ('chat', 'branch', 'helper', 'automation')),
    -- The `import_key` of the conversation it came from.
    ADD COLUMN import_parent text CHECK (import_parent IS NULL OR char_length(import_parent) <= 300),
    -- Where it took place, as the other agent names it.
    ADD COLUMN import_channel text CHECK (import_channel IS NULL OR char_length(import_channel) <= 100);

-- What was imported before was read as conversations of a person.
UPDATE conversations SET import_kind = 'chat' WHERE imported_from IS NOT NULL;
CREATE INDEX conversations_import_parent ON conversations (tenant_id, user_id, import_parent)
    WHERE import_parent IS NOT NULL;

-- What each import made, so that the same archive adds nothing twice and an import can be undone.
CREATE TABLE agent_import_items (
    import_id   uuid NOT NULL REFERENCES agent_imports(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('conversation', 'file', 'folder', 'document', 'skill', 'secret',
                                              'provider', 'automation', 'list', 'task')),
    object_id   uuid NOT NULL,
    -- How the other agent names it.
    source_key  text CHECK (source_key IS NULL OR char_length(source_key) <= 300),
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (import_id, kind, object_id)
);
CREATE INDEX agent_import_items_source ON agent_import_items (tenant_id, user_id, kind, source_key)
    WHERE source_key IS NOT NULL;
ALTER TABLE agent_import_items ENABLE ROW LEVEL SECURITY;
CREATE POLICY agent_import_items_own ON agent_import_items FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON agent_import_items TO bragnan_app;

-- The work of an import is the worker's: what was asked of it, and where it is.
ALTER TABLE agent_imports
    ADD COLUMN asked      jsonb,
    ADD COLUMN steps      jsonb NOT NULL DEFAULT '[]',
    ADD COLUMN started_at timestamptz;

-- Whole files that Bragnan keeps for a member outside of their files, encrypted with a key of their own that
-- the vault's master key protects: the archive an import came from (its `id` is the import's).
CREATE TABLE kept_files (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        text NOT NULL CHECK (kind IN ('import_archive')),
    backend_id  uuid NOT NULL REFERENCES storage_backends(id),
    object_key  text NOT NULL CHECK (char_length(object_key) <= 512),
    -- Of what is stored, encrypted; `plain_size` is that of the file itself.
    size        bigint NOT NULL CHECK (size >= 0),
    sha256      text NOT NULL CHECK (char_length(sha256) = 64),
    plain_size  bigint NOT NULL CHECK (plain_size >= 0),
    -- An archive fetched over SSH: links are left out rather than refused.
    skip_links  boolean NOT NULL DEFAULT false,
    key_version integer NOT NULL,
    wrapped_dek bytea NOT NULL,
    ciphertext  bytea NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX kept_files_backend ON kept_files (backend_id);
CREATE INDEX kept_files_user ON kept_files (user_id, kind);
ALTER TABLE kept_files ENABLE ROW LEVEL SECURITY;
CREATE POLICY kept_files_own ON kept_files FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user());
GRANT SELECT, INSERT, DELETE ON kept_files TO bragnan_app;
-- Its object goes with it, as that of a file does.
CREATE TRIGGER kept_files_orphan AFTER DELETE ON kept_files
    FOR EACH ROW EXECUTE FUNCTION file_versions_orphan();

-- Everything a storage holds: what a change of storage moves, and what the purge must not delete. The system
-- path alone reads it.
CREATE VIEW stored_objects AS
    SELECT id, tenant_id, backend_id, object_key, size, sha256 FROM file_versions
    UNION ALL
    SELECT id, tenant_id, backend_id, object_key, size, sha256 FROM kept_files;
REVOKE ALL ON stored_objects FROM PUBLIC, bragnan_app;

-- How much a storage holds, for its administrator, who sees no more of what members keep.
CREATE FUNCTION app_stored_on(p_backend uuid, OUT objects bigint, OUT bytes bigint)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT count(*), coalesce(sum(size), 0)::bigint FROM stored_objects
    WHERE backend_id = p_backend AND (app_tenant() IS NULL OR tenant_id = app_tenant())
$$;
REVOKE ALL ON FUNCTION app_stored_on(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_stored_on(uuid) TO bragnan_app;

-- As in 20261212000001, for everything a storage holds.
CREATE OR REPLACE FUNCTION app_storage_migration_manifest(p_id uuid) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    m storage_migrations;
    n integer;
BEGIN
    SELECT * INTO m FROM storage_migrations WHERE id = p_id FOR UPDATE;
    -- The application role may only reach its own tenant's migrations, as an administrator.
    IF m.id IS NULL OR (app_tenant() IS NOT NULL AND (m.tenant_id <> app_tenant() OR NOT app_is_instance_admin())) THEN
        RAISE EXCEPTION 'storage migration not found' USING ERRCODE = 'P0002';
    END IF;
    INSERT INTO storage_migration_items (migration_id, version_id, object_key, size, sha256)
    SELECT m.id, v.id, v.object_key, v.size, v.sha256 FROM stored_objects v
    WHERE v.backend_id = m.source_id AND v.tenant_id = m.tenant_id
    ON CONFLICT DO NOTHING;
    GET DIAGNOSTICS n = ROW_COUNT;
    IF n > 0 THEN
        UPDATE storage_migrations SET status = 'copying', updated_at = now(),
            total_objects = (SELECT count(*) FROM storage_migration_items WHERE migration_id = m.id),
            total_bytes = (SELECT coalesce(sum(size), 0) FROM storage_migration_items WHERE migration_id = m.id)
        WHERE id = m.id;
    END IF;
    RETURN n;
END $$;

-- The administrator's actions on a migration. Bytes are never deleted here: copies that are no
-- longer needed go to storage_orphans, whose purge checks that no version still uses them.
CREATE OR REPLACE FUNCTION app_storage_migration_action(p_id uuid, p_action text) RETURNS integer
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
DECLARE
    m storage_migrations;
    n integer := 0;
BEGIN
    SELECT * INTO m FROM storage_migrations WHERE id = p_id FOR UPDATE;
    IF m.id IS NULL OR (app_tenant() IS NOT NULL AND (m.tenant_id <> app_tenant() OR NOT app_is_instance_admin())) THEN
        RAISE EXCEPTION 'storage migration not found' USING ERRCODE = 'P0002';
    END IF;

    IF p_action = 'switch' AND m.status = 'ready' THEN
        n := app_storage_migration_manifest(p_id);
        IF n > 0 THEN
            RETURN n;
        END IF;
        UPDATE file_versions v SET backend_id = m.target_id
        FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified' AND v.id = i.version_id AND v.backend_id = m.source_id;
        UPDATE kept_files v SET backend_id = m.target_id
        FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified' AND v.id = i.version_id AND v.backend_id = m.source_id;
        -- Copies of versions deleted during the migration are not needed on the target.
        INSERT INTO storage_orphans (backend_id, object_key)
        SELECT m.target_id, i.object_key FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified'
          AND NOT EXISTS (SELECT 1 FROM stored_objects v WHERE v.id = i.version_id);
        UPDATE storage_migrations SET status = 'switched', switched_at = now(), updated_at = now() WHERE id = m.id;

    ELSIF p_action = 'retry' AND m.status = 'failed' THEN
        UPDATE storage_migration_items SET status = 'pending', attempts = 0, error = NULL
        WHERE migration_id = m.id AND status = 'failed';
        UPDATE storage_migrations SET status = 'copying', failed_objects = 0, last_error = NULL, updated_at = now()
        WHERE id = m.id;

    ELSIF p_action IN ('cancel', 'rollback')
          AND ((p_action = 'cancel' AND m.status IN ('copying', 'ready', 'failed'))
               OR (p_action = 'rollback' AND m.status = 'switched')) THEN
        IF p_action = 'rollback' THEN
            UPDATE file_versions v SET backend_id = m.source_id
            FROM storage_migration_items i
            WHERE i.migration_id = m.id AND i.status = 'verified' AND v.id = i.version_id AND v.backend_id = m.target_id;
            UPDATE kept_files v SET backend_id = m.source_id
            FROM storage_migration_items i
            WHERE i.migration_id = m.id AND i.status = 'verified' AND v.id = i.version_id AND v.backend_id = m.target_id;
        END IF;
        INSERT INTO storage_orphans (backend_id, object_key)
        SELECT m.target_id, i.object_key FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified';
        IF m.source_was_active THEN
            UPDATE storage_backends SET is_active = false, updated_at = now()
            WHERE tenant_id = m.tenant_id AND is_active AND id <> m.source_id;
            UPDATE storage_backends SET is_active = true, updated_at = now() WHERE id = m.source_id;
        END IF;
        UPDATE storage_migrations
        SET status = CASE WHEN p_action = 'cancel' THEN 'cancelled'::storage_migration_status ELSE 'rolled_back' END,
            finished_at = now(), updated_at = now()
        WHERE id = m.id;

    ELSIF p_action = 'delete_source' AND m.status = 'switched' THEN
        INSERT INTO storage_orphans (backend_id, object_key)
        SELECT m.source_id, i.object_key FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified';
        UPDATE storage_migrations SET status = 'source_deleted', finished_at = now(), updated_at = now() WHERE id = m.id;

    ELSE
        RAISE EXCEPTION 'storage migration action not allowed' USING ERRCODE = 'P0001';
    END IF;
    RETURN n;
END $$;
