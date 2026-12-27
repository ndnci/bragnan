-- Files kept tidy (ADR-0228): what Bragnan makes and what people send it have a folder each, and a request
-- remembers the name of a file that was deleted for good.

-- The folder where files of a kind go when nothing else says where: `made` by Bragnan, or `sent` with a message. It is
-- known by this and not by its name, which people change as they like. One of each at most in a workspace.
ALTER TABLE folders ADD COLUMN role text CHECK (role IN ('made', 'sent'));
CREATE UNIQUE INDEX folders_role ON folders (workspace_id, role) WHERE role IS NOT NULL AND deleted_at IS NULL;

-- What a request made or was sent, and is no more: enough to say so in its place in the conversation. It goes with the
-- request, and only the person whose request it is reads it.
CREATE TABLE run_files_gone (
    run_id      uuid NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
    -- No longer in `files`.
    file_id     uuid NOT NULL,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    name        text NOT NULL,
    mime        text NOT NULL,
    -- Its place among the files that came with the message; nothing when the request made it.
    position    smallint,
    -- When it was put in the trash: what the person did, not the day the trash was emptied.
    deleted_at  timestamptz NOT NULL,
    PRIMARY KEY (run_id, file_id)
);
CREATE INDEX run_files_gone_file_idx ON run_files_gone (file_id);

ALTER TABLE run_files_gone ENABLE ROW LEVEL SECURITY;
CREATE POLICY run_files_gone_read ON run_files_gone FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM runs r WHERE r.id = run_id AND r.user_id = app_user()));
GRANT SELECT ON run_files_gone TO bragnan_app;

-- However it is deleted: one by one, with the trash, by itself after a while, or by another member of the space. The
-- requests of the others are none of the business of who deletes it: hence the rights of the owner of the tables.
CREATE FUNCTION remember_file_gone() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
    INSERT INTO run_files_gone (run_id, file_id, tenant_id, name, mime, position, deleted_at)
    SELECT r.id, OLD.id, r.tenant_id, OLD.name, OLD.mime, a.position, coalesce(OLD.deleted_at, now())
    FROM message_attachments a
    JOIN messages m ON m.id = a.message_id
    JOIN runs r ON r.id = m.run_id
    -- When a whole account goes, nothing is left to tell.
    JOIN tenants t ON t.id = r.tenant_id
    WHERE a.file_id = OLD.id
    ON CONFLICT DO NOTHING;
    IF OLD.provenance ->> 'run_id' ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' THEN
        INSERT INTO run_files_gone (run_id, file_id, tenant_id, name, mime, deleted_at)
        SELECT r.id, OLD.id, r.tenant_id, OLD.name, OLD.mime, coalesce(OLD.deleted_at, now())
        FROM runs r JOIN tenants t ON t.id = r.tenant_id
        WHERE r.id = (OLD.provenance ->> 'run_id')::uuid AND r.tenant_id = OLD.tenant_id
        ON CONFLICT DO NOTHING;
    END IF;
    RETURN OLD;
END $$;
CREATE TRIGGER files_remember_gone BEFORE DELETE ON files FOR EACH ROW
    WHEN (current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION remember_file_gone();
