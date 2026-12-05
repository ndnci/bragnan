-- Files (S-001..S-003): storage backends, folders, files with versions, favorites, trash, scan
-- state and expiring share links. File bytes live in an object store (local disk or
-- S3-compatible); the database keeps metadata and where each version's bytes are.

CREATE TYPE storage_backend_kind AS ENUM ('local', 's3');

-- Where file bytes are stored. One backend per tenant is active (new uploads go there). Existing
-- versions keep pointing at the backend that holds them, so switching never breaks a file. S3
-- credentials are sealed by the vault (purpose "storage.credentials"). Instance administrators only.
CREATE TABLE storage_backends (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    kind             storage_backend_kind NOT NULL,
    label            text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    -- s3: {endpoint, region, bucket, prefix, path_style}. Never credentials.
    config           jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(config) = 'object'),
    allow_private    boolean NOT NULL DEFAULT false,
    key_version      integer,
    wrapped_dek      bytea,
    ciphertext       bytea,
    -- Last four characters of the access key, to recognise it.
    key_hint         text CHECK (key_hint IS NULL OR char_length(key_hint) <= 8),
    is_active        boolean NOT NULL DEFAULT false,
    last_test_at     timestamptz,
    last_test_ok     boolean,
    last_test_error  text CHECK (last_test_error IS NULL OR char_length(last_test_error) <= 200),
    created_by       uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CHECK ((key_version IS NULL) = (ciphertext IS NULL) AND (ciphertext IS NULL) = (wrapped_dek IS NULL)),
    CHECK (kind = 'local' OR ciphertext IS NOT NULL)
);
CREATE UNIQUE INDEX storage_backends_one_active ON storage_backends (tenant_id) WHERE is_active;
CREATE UNIQUE INDEX storage_backends_one_local ON storage_backends (tenant_id) WHERE kind = 'local';

ALTER TABLE storage_backends ENABLE ROW LEVEL SECURITY;
CREATE POLICY storage_backends_admin ON storage_backends FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_is_instance_admin())
    WITH CHECK (tenant_id = app_tenant() AND app_is_instance_admin());
GRANT SELECT, INSERT, UPDATE, DELETE ON storage_backends TO bragnan_app;

-- Per-person quota override (bytes); NULL uses the instance default (BRAGNAN_STORAGE_QUOTA_MB).
ALTER TABLE users ADD COLUMN storage_quota_bytes bigint CHECK (storage_quota_bytes IS NULL OR storage_quota_bytes >= 0);

CREATE TABLE folders (
    id            uuid PRIMARY KEY,
    tenant_id     uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id  uuid NOT NULL,
    parent_id     uuid REFERENCES folders(id) ON DELETE CASCADE,
    name          text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 255 AND name !~ '[/\\]' AND name NOT IN ('.', '..')),
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    -- In the trash since then (with everything inside it).
    deleted_at    timestamptz,
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX folders_unique_name ON folders
    (workspace_id, coalesce(parent_id, '00000000-0000-0000-0000-000000000000'::uuid), lower(name))
    WHERE deleted_at IS NULL;
CREATE INDEX folders_parent_idx ON folders (parent_id);

CREATE TYPE file_scan_status AS ENUM ('pending', 'clean', 'infected', 'skipped', 'failed');

CREATE TABLE files (
    id               uuid PRIMARY KEY,
    tenant_id        uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    workspace_id     uuid NOT NULL,
    folder_id        uuid REFERENCES folders(id) ON DELETE CASCADE,
    name             text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 255 AND name !~ '[/\\[:cntrl:]]' AND name NOT IN ('.', '..')),
    -- Of the current version: sniffed from the content, not taken from the client.
    mime             text NOT NULL CHECK (char_length(mime) <= 120),
    size             bigint NOT NULL CHECK (size >= 0),
    sha256           text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    current_version  integer NOT NULL DEFAULT 1,
    tags             text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 20),
    -- Where it came from: {"source": "upload" | "agent" | "automation" | "connector" | "import", "run_id"?, …}
    provenance       jsonb NOT NULL DEFAULT '{"source": "upload"}'::jsonb CHECK (jsonb_typeof(provenance) = 'object'),
    -- Malware scan of the current version. `infected` files are quarantined: never served.
    scan_status      file_scan_status NOT NULL DEFAULT 'pending',
    scan_detail      text CHECK (scan_detail IS NULL OR char_length(scan_detail) <= 200),
    created_by       uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    deleted_at       timestamptz,
    deleted_by       uuid REFERENCES users(id) ON DELETE SET NULL,
    FOREIGN KEY (tenant_id, workspace_id) REFERENCES workspaces(tenant_id, id) ON DELETE CASCADE
);
CREATE UNIQUE INDEX files_unique_name ON files
    (workspace_id, coalesce(folder_id, '00000000-0000-0000-0000-000000000000'::uuid), lower(name))
    WHERE deleted_at IS NULL;
CREATE INDEX files_folder_idx ON files (workspace_id, folder_id) WHERE deleted_at IS NULL;
CREATE INDEX files_trash_idx ON files (deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX files_scan_idx ON files (created_at) WHERE scan_status = 'pending';
CREATE INDEX files_tags_idx ON files USING gin (tags);
CREATE INDEX files_name_trgm_idx ON files USING gin (lower(name) gin_trgm_ops);

CREATE TABLE file_versions (
    id          uuid PRIMARY KEY,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id     uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    version     integer NOT NULL CHECK (version >= 1),
    backend_id  uuid NOT NULL REFERENCES storage_backends(id),
    object_key  text NOT NULL CHECK (char_length(object_key) <= 512),
    size        bigint NOT NULL CHECK (size >= 0),
    sha256      text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    mime        text NOT NULL CHECK (char_length(mime) <= 120),
    created_by  uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (file_id, version),
    UNIQUE (backend_id, object_key)
);
CREATE INDEX file_versions_owner_idx ON file_versions (created_by);
CREATE INDEX file_versions_backend_idx ON file_versions (backend_id);

-- Objects to remove from their store once nothing points at them (a deleted version, a purged
-- file, an abandoned upload). Filled by a trigger in the same transaction; emptied by the worker.
CREATE TABLE storage_orphans (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    backend_id  uuid NOT NULL REFERENCES storage_backends(id) ON DELETE CASCADE,
    object_key  text NOT NULL,
    attempts    integer NOT NULL DEFAULT 0,
    created_at  timestamptz NOT NULL DEFAULT now(),
    next_attempt_at timestamptz NOT NULL DEFAULT now()
);

CREATE FUNCTION file_versions_orphan() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
BEGIN
    INSERT INTO storage_orphans (backend_id, object_key) VALUES (OLD.backend_id, OLD.object_key);
    RETURN OLD;
END $$;
CREATE TRIGGER file_versions_orphan AFTER DELETE ON file_versions
    FOR EACH ROW EXECUTE FUNCTION file_versions_orphan();

CREATE TABLE file_favorites (
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    file_id     uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    tenant_id   uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    created_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, file_id)
);

-- Expiring share links: anyone with the link can download the file until it expires, is revoked
-- or reaches its download limit. Only a hash of the token is stored.
CREATE TABLE file_links (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    file_id        uuid NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    token_hash     bytea NOT NULL UNIQUE,
    expires_at     timestamptz NOT NULL,
    max_downloads  integer CHECK (max_downloads IS NULL OR max_downloads BETWEEN 1 AND 10000),
    downloads      integer NOT NULL DEFAULT 0,
    created_by     uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    revoked_at     timestamptz
);
CREATE INDEX file_links_file_idx ON file_links (file_id);

ALTER TABLE folders ENABLE ROW LEVEL SECURITY;
ALTER TABLE files ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_versions ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_favorites ENABLE ROW LEVEL SECURITY;
ALTER TABLE file_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE storage_orphans ENABLE ROW LEVEL SECURITY;

-- Workspace members read; owners, admins and members write (viewers only read).
CREATE POLICY folders_read ON folders FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY folders_write ON folders FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY files_read ON files FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND workspace_id = ANY (app_workspaces()));
CREATE POLICY files_write ON files FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND app_can_write(workspace_id))
    WITH CHECK (tenant_id = app_tenant() AND app_can_write(workspace_id));
CREATE POLICY file_versions_read ON file_versions FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY file_versions_write ON file_versions FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));
CREATE POLICY file_favorites_own ON file_favorites FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant() AND user_id = app_user())
    WITH CHECK (tenant_id = app_tenant() AND user_id = app_user()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY file_links_read ON file_links FOR SELECT TO bragnan_app
    USING (tenant_id = app_tenant() AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id));
CREATE POLICY file_links_write ON file_links FOR ALL TO bragnan_app
    USING (tenant_id = app_tenant()
           AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)))
    WITH CHECK (tenant_id = app_tenant() AND created_by = app_user()
                AND EXISTS (SELECT 1 FROM files f WHERE f.id = file_id AND app_can_write(f.workspace_id)));

GRANT SELECT, INSERT, UPDATE, DELETE ON folders, files, file_favorites TO bragnan_app;
GRANT SELECT, INSERT, DELETE ON file_versions TO bragnan_app;
GRANT SELECT, INSERT ON file_links TO bragnan_app;
GRANT UPDATE (revoked_at) ON file_links TO bragnan_app;

-- Where the bytes of a version are, for the app path that serves a file it may read. Backends
-- themselves (and their credentials) stay with administrators and the system path.
CREATE FUNCTION app_file_backend(p_version uuid) RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public AS $$
    SELECT v.backend_id FROM file_versions v JOIN files f ON f.id = v.file_id
    WHERE v.id = p_version AND f.tenant_id = app_tenant() AND f.workspace_id = ANY (app_workspaces())
$$;
REVOKE ALL ON FUNCTION app_file_backend(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_file_backend(uuid) TO bragnan_app;
