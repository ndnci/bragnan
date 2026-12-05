-- Storage migrations (S-004): move every stored version of a tenant from one backend to another.
--
-- A migration snapshots a manifest (one item per version on the source), copies each object to the
-- target under the same opaque key, verifies size and SHA-256 against what the version recorded,
-- then switches all versions to the target in one transaction. Source objects stay until an
-- administrator deletes them separately; until then the migration can be rolled back.

CREATE TYPE storage_migration_status AS ENUM
    ('copying', 'ready', 'switched', 'failed', 'cancelled', 'rolled_back', 'source_deleted');

CREATE TABLE storage_migrations (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    source_id        uuid NOT NULL REFERENCES storage_backends(id) ON DELETE CASCADE,
    target_id        uuid NOT NULL REFERENCES storage_backends(id) ON DELETE CASCADE,
    -- New uploads go to the target while copying; a cancel or a rollback makes the source active again.
    source_was_active boolean NOT NULL DEFAULT false,
    status           storage_migration_status NOT NULL DEFAULT 'copying',
    total_objects    integer NOT NULL DEFAULT 0,
    total_bytes      bigint NOT NULL DEFAULT 0,
    copied_objects   integer NOT NULL DEFAULT 0,
    copied_bytes     bigint NOT NULL DEFAULT 0,
    failed_objects   integer NOT NULL DEFAULT 0,
    last_error       text CHECK (last_error IS NULL OR char_length(last_error) <= 300),
    created_by       uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    switched_at      timestamptz,
    finished_at      timestamptz,
    CHECK (source_id <> target_id)
);
-- One open migration per tenant: copying, failed (to retry or cancel), ready to switch, or
-- switched and waiting for the source copies to be deleted or the switch to be rolled back.
CREATE UNIQUE INDEX storage_migrations_one_open ON storage_migrations (tenant_id)
    WHERE status IN ('copying', 'failed', 'ready', 'switched');

CREATE TYPE storage_migration_item_status AS ENUM ('pending', 'verified', 'failed');

CREATE TABLE storage_migration_items (
    migration_id  uuid NOT NULL REFERENCES storage_migrations(id) ON DELETE CASCADE,
    version_id    uuid NOT NULL,
    object_key    text NOT NULL,
    size          bigint NOT NULL,
    sha256        text NOT NULL,
    status        storage_migration_item_status NOT NULL DEFAULT 'pending',
    attempts      integer NOT NULL DEFAULT 0,
    error         text CHECK (error IS NULL OR char_length(error) <= 200),
    PRIMARY KEY (migration_id, version_id)
);
CREATE INDEX storage_migration_items_pending ON storage_migration_items (migration_id) WHERE status = 'pending';

-- Administrators see and drive migrations; items stay with the system path (the worker).
ALTER TABLE storage_migrations ENABLE ROW LEVEL SECURITY;
ALTER TABLE storage_migration_items ENABLE ROW LEVEL SECURITY;
CREATE POLICY storage_migrations_admin ON storage_migrations FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE ON storage_migrations TO bragnan_app;

-- Adds to the manifest every version on the source not in it yet (all of them when starting;
-- uploads that reached the source meanwhile later on) and returns how many were added.
CREATE FUNCTION app_storage_migration_manifest(p_id uuid) RETURNS integer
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
    SELECT m.id, v.id, v.object_key, v.size, v.sha256 FROM file_versions v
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
CREATE FUNCTION app_storage_migration_action(p_id uuid, p_action text) RETURNS integer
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
        -- Copies of versions deleted during the migration are not needed on the target.
        INSERT INTO storage_orphans (backend_id, object_key)
        SELECT m.target_id, i.object_key FROM storage_migration_items i
        WHERE i.migration_id = m.id AND i.status = 'verified'
          AND NOT EXISTS (SELECT 1 FROM file_versions v WHERE v.id = i.version_id);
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

REVOKE ALL ON FUNCTION app_storage_migration_manifest(uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION app_storage_migration_action(uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_storage_migration_manifest(uuid) TO bragnan_app;
GRANT EXECUTE ON FUNCTION app_storage_migration_action(uuid, text) TO bragnan_app;
