-- Notes that name each other, and comments on files (ADR-0218).

-- What a name between double brackets is compared by: without `.md`, whatever its case.
CREATE FUNCTION note_key(p_name text) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT left(lower(normalize(regexp_replace(btrim(p_name), '\.(md|markdown)$', '', 'i'), NFC)), 260)
$$;
CREATE INDEX files_note_key_idx ON files (workspace_id, note_key(name)) WHERE deleted_at IS NULL;

-- The names each version of a Markdown file writes between double brackets: going back to a version needs nothing more.
CREATE TABLE note_links (
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id    uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    version    integer NOT NULL,
    key        text NOT NULL CHECK (char_length(key) BETWEEN 1 AND 260),
    -- As it is written there, for a file that does not exist yet.
    name       text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 255),
    PRIMARY KEY (file_id, version, key),
    FOREIGN KEY (file_id, version) REFERENCES file_versions(file_id, version) ON DELETE CASCADE
);
CREATE INDEX note_links_key_idx ON note_links (tenant_id, key);

-- The versions whose names were read. Those from before are read a few at a time by the worker.
ALTER TABLE file_versions ADD COLUMN links_read_at timestamptz;
CREATE INDEX file_versions_links_idx ON file_versions (created_at)
    WHERE links_read_at IS NULL AND mime = 'text/markdown';
GRANT UPDATE (links_read_at) ON file_versions TO bragnan_app;

-- Names a file had: what was written with one still leads to it.
CREATE TABLE note_names (
    tenant_id  uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id    uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    key        text NOT NULL CHECK (char_length(key) BETWEEN 1 AND 260),
    left_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (file_id, key)
);
CREATE INDEX note_names_key_idx ON note_names (tenant_id, key);

CREATE FUNCTION files_keep_name() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO note_names (tenant_id, file_id, key)
    VALUES (OLD.tenant_id, OLD.id, note_key(OLD.name))
    ON CONFLICT (file_id, key) DO UPDATE SET left_at = now();
    DELETE FROM note_names WHERE file_id = NEW.id AND key = note_key(NEW.name);
    RETURN NULL;
END $$;
-- A backup put back brings its own former names.
CREATE TRIGGER files_keep_name AFTER UPDATE OF name ON files
    FOR EACH ROW WHEN (note_key(OLD.name) IS DISTINCT FROM note_key(NEW.name)
                       AND current_setting('app.restoring', true) IS DISTINCT FROM 'on')
    EXECUTE FUNCTION files_keep_name();

-- The file a name leads to in a space: the one of that name (in the same folder first, then the last changed), or the last
-- one that had it. Read with the rights of whoever asks.
CREATE FUNCTION note_target(p_workspace uuid, p_folder uuid, p_key text) RETURNS uuid
LANGUAGE sql STABLE AS $$
    SELECT coalesce(
        (SELECT f.id FROM files f
         WHERE f.workspace_id = p_workspace AND f.deleted_at IS NULL AND note_key(f.name) = p_key
         ORDER BY (f.folder_id IS NOT DISTINCT FROM p_folder) DESC, f.updated_at DESC, f.id LIMIT 1),
        (SELECT f.id FROM note_names n JOIN files f ON f.id = n.file_id
         WHERE f.workspace_id = p_workspace AND f.deleted_at IS NULL AND n.key = p_key
         ORDER BY n.left_at DESC, f.id LIMIT 1))
$$;

-- What people write beside a file, and the answers under it.
CREATE TABLE file_comments (
    id           uuid PRIMARY KEY,
    tenant_id    uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id      uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    -- The comment this one answers: answers have none of their own.
    parent_id    uuid REFERENCES file_comments(id) ON DELETE CASCADE,
    author_id    uuid REFERENCES users(id) ON DELETE SET NULL,
    -- Written by the assistant of its author.
    by_assistant boolean NOT NULL DEFAULT false,
    -- The words of the file it is about, as they were.
    quote        text CHECK (char_length(quote) BETWEEN 1 AND 500),
    body         text NOT NULL CHECK (char_length(body) BETWEEN 1 AND 4000),
    created_at   timestamptz NOT NULL DEFAULT now(),
    edited_at    timestamptz,
    resolved_at  timestamptz,
    resolved_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    CHECK (parent_id IS NULL OR (quote IS NULL AND resolved_at IS NULL))
);
CREATE INDEX file_comments_file_idx ON file_comments (file_id, created_at);
CREATE INDEX file_comments_parent_idx ON file_comments (parent_id);

ALTER TABLE note_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE note_names ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_comments ENABLE ROW LEVEL SECURITY;

-- Whoever reads a file reads what goes with it; whoever may change it writes there.
CREATE POLICY note_links_read ON note_links FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY note_links_write ON note_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY note_names_read ON note_names FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY note_names_write ON note_names FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY file_comments_read ON file_comments FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY file_comments_write ON file_comments FOR INSERT TO bragnan_app
    WITH CHECK (tenant_id = app_tenant() AND author_id = app_user()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY file_comments_change ON file_comments FOR UPDATE TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY file_comments_delete ON file_comments FOR DELETE TO bragnan_app
    USING (tenant_id = app_tenant() AND author_id = app_user());

GRANT SELECT, INSERT, UPDATE, DELETE ON note_links, note_names TO bragnan_app;
GRANT SELECT, INSERT, DELETE ON file_comments TO bragnan_app;
GRANT UPDATE (body, edited_at, resolved_at, resolved_by) ON file_comments TO bragnan_app;
GRANT EXECUTE ON FUNCTION note_key(text), note_target(uuid, uuid, text) TO bragnan_app;
